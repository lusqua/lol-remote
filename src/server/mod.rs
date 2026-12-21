// The web server the phone talks to.
//
//   GET  /, /style.css, /app.js   the UI (ui.rs)
//   POST /api/login               PIN -> session cookie (auth.rs)
//   GET  /api/state               aggregated state (../state.rs)
//   POST /api/settings            auto accept on/off
//   *    /lcu/...                 forwarded to the League client (proxy.rs)
mod auth;
mod proxy;
mod ui;

use std::io::Read;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{json, Value};
use tiny_http::{Header, Request, Response};

use crate::config::Config;
use crate::lcu::Lcu;
use crate::state::StateCache;
use crate::{automation, log};

const WORKERS: usize = 4;
const MAX_BODY: u64 = 200_000;

/// Everything the request handlers and the automations share.
pub struct Ctx {
    pub dir: PathBuf,
    pub cfg: Mutex<Config>,
    pub lcu: Lcu,
    pub state: StateCache,
    auth: auth::Auth,
    assets: proxy::AssetCache,
    stop: AtomicBool,
}

impl Ctx {
    pub fn config(&self) -> Config {
        self.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn current_state(&self) -> Value {
        self.state.get(&self.lcu, self.config().auto_accept)
    }

    /// Turns auto accept on or off and remembers it in config.json.
    pub fn set_auto_accept(&self, on: bool) {
        let mut cfg = self.cfg.lock().unwrap_or_else(|e| e.into_inner());
        cfg.auto_accept = on;
        cfg.save(&self.dir);
        drop(cfg);
        self.state.invalidate();
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

pub struct Server {
    ctx: Arc<Ctx>,
    threads: Vec<JoinHandle<()>>,
}

/// Reads config.json and starts serving. The server runs until stop().
pub fn start(dir: &Path) -> Result<Server, String> {
    let cfg = Config::load(dir);
    let http = tiny_http::Server::http(("0.0.0.0", cfg.port)).map_err(|e| format!("port {}: {e}", cfg.port))?;
    let http = Arc::new(http);
    let ctx = Arc::new(Ctx {
        dir: dir.to_path_buf(),
        lcu: Lcu::new(&cfg.league_path),
        cfg: Mutex::new(cfg),
        state: StateCache::default(),
        auth: auth::Auth::default(),
        assets: proxy::AssetCache::default(),
        stop: AtomicBool::new(false),
    });

    let mut threads = Vec::new();
    for _ in 0..WORKERS {
        let (http, ctx) = (http.clone(), ctx.clone());
        threads.push(std::thread::spawn(move || {
            while !ctx.stopped() {
                match http.recv_timeout(Duration::from_millis(300)) {
                    Ok(Some(mut req)) => route(&ctx, &mut req).send(req),
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        }));
    }
    let c = ctx.clone();
    threads.push(std::thread::spawn(move || automation::run(c)));

    let server = Server { ctx, threads };
    log!("LoL Remote is running at {}", server.url());
    Ok(server)
}

impl Server {
    /// Address to open on the phone.
    pub fn url(&self) -> String {
        format!("http://{}:{}", local_ip(), self.port())
    }

    pub fn port(&self) -> u16 {
        self.ctx.config().port
    }

    pub fn pin(&self) -> String {
        self.ctx.config().pin
    }

    pub fn auto_accept(&self) -> bool {
        self.ctx.config().auto_accept
    }

    pub fn set_auto_accept(&self, on: bool) {
        self.ctx.set_auto_accept(on);
    }

    /// A match is being found or set up: not the moment to restart.
    pub fn busy(&self) -> bool {
        matches!(self.ctx.current_state()["phase"].as_str(), Some("Matchmaking" | "ReadyCheck" | "ChampSelect"))
    }

    pub fn stop(self) {
        self.ctx.stop.store(true, Ordering::Relaxed);
        for t in self.threads {
            let _ = t.join();
        }
        log!("server stopped");
    }
}

// the address of the network interface that reaches the outside
fn local_ip() -> String {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("8.8.8.8:80").and_then(|_| s.local_addr()))
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

fn route(ctx: &Arc<Ctx>, req: &mut Request) -> Reply {
    let method = req.method().to_string().to_uppercase();
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("/");

    if method == "GET" {
        if let Some(file) = ui::file(&ctx.dir, path) {
            return file;
        }
    }
    if method == "POST" && path == "/api/login" {
        return login(ctx, req);
    }
    if !auth::has_session(header(req, "Cookie"), &ctx.config().secret) {
        return Reply::message(401, "Not authenticated");
    }
    match (method.as_str(), path) {
        ("GET", "/api/state") => Reply::json(200, &ctx.current_state()),
        ("POST", "/api/settings") => settings(ctx, req),
        _ if url.starts_with("/lcu/") => proxy::forward(ctx, &method, &url[4..], req),
        _ => Reply::message(404, "Not found"),
    }
}

fn login(ctx: &Ctx, req: &mut Request) -> Reply {
    let ip = req.remote_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    let body: Value = read_body(req).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let pin = match &body["pin"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let cfg = ctx.config();
    match ctx.auth.login(&ip, &pin, &cfg.pin) {
        auth::Login::Ok => Reply::json(200, &json!({ "ok": true })).with_cookie(auth::session_cookie(&cfg.secret)),
        auth::Login::Wrong => Reply::message(401, "Wrong PIN"),
        auth::Login::Locked => Reply::message(429, "Too many attempts. Wait 1 minute."),
    }
}

fn settings(ctx: &Ctx, req: &mut Request) -> Reply {
    let body: Value = match read_body(req).map(|b| if b.is_empty() { Ok(json!({})) } else { serde_json::from_slice(&b) }) {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return Reply::message(500, &e.to_string()),
        Err(e) => return Reply::message(500, e),
    };
    if let Some(on) = body["autoAccept"].as_bool() {
        ctx.set_auto_accept(on);
    }
    Reply::json(200, &json!({ "autoAccept": ctx.config().auto_accept }))
}

fn header<'a>(req: &'a Request, name: &'static str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

fn read_body(req: &mut Request) -> Result<Vec<u8>, &'static str> {
    let mut body = Vec::new();
    req.as_reader().take(MAX_BODY + 1).read_to_end(&mut body).map_err(|_| "could not read the request")?;
    if body.len() as u64 > MAX_BODY {
        return Err("body too large");
    }
    Ok(body)
}

/// What a handler answers. JSON and never cached, unless said otherwise.
pub struct Reply {
    status: u16,
    content_type: String,
    cache: &'static str,
    cookie: Option<String>,
    body: Vec<u8>,
}

impl Reply {
    fn bytes(status: u16, content_type: &str, body: Vec<u8>) -> Reply {
        Reply { status, content_type: content_type.to_string(), cache: "no-store", cookie: None, body }
    }

    fn json(status: u16, value: &Value) -> Reply {
        Reply::bytes(status, "application/json; charset=utf-8", value.to_string().into_bytes())
    }

    fn message(status: u16, message: &str) -> Reply {
        Reply::json(status, &json!({ "message": message }))
    }

    /// The browser may keep this for a week (champion and rune images).
    fn cached(mut self) -> Reply {
        self.cache = "private, max-age=604800";
        self
    }

    fn with_cookie(mut self, cookie: String) -> Reply {
        self.cookie = Some(cookie);
        self
    }

    fn send(self, req: Request) {
        let mut res = Response::from_data(self.body).with_status_code(self.status);
        let headers = [("Content-Type", Some(self.content_type)), ("Cache-Control", Some(self.cache.to_string())), ("Set-Cookie", self.cookie)];
        for (name, value) in headers {
            if let Some(h) = value.and_then(|v| Header::from_bytes(name.as_bytes(), v.as_bytes()).ok()) {
                res.add_header(h);
            }
        }
        let _ = req.respond(res);
    }
}
