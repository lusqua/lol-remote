// /lcu/...: forwards a fixed set of routes to the League client.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tiny_http::Request;

use super::{read_body, Ctx, Reply};
use crate::log;

/// The only LCU routes the phone can reach.
const ALLOWED: [&str; 6] = ["/lol-gameflow/", "/lol-matchmaking/", "/lol-champ-select/", "/lol-perks/", "/lol-lobby/", "/lol-game-data/assets/"];
const ASSETS: &str = "/lol-game-data/assets/";
const JSON: &str = "application/json; charset=utf-8";

pub fn forward(ctx: &Arc<Ctx>, method: &str, target: &str, req: &mut Request) -> Reply {
    if !ALLOWED.iter().any(|p| target.starts_with(p)) || target.contains("..") {
        return Reply::message(403, "Path not allowed");
    }
    let is_asset = method == "GET" && target.starts_with(ASSETS);
    if is_asset {
        if let Some((content_type, body)) = ctx.assets.get(target) {
            return Reply::bytes(200, &content_type, body).cached();
        }
    }

    let body = match method {
        "POST" | "PUT" | "PATCH" => match read_body(req) {
            Ok(b) => Some(b),
            Err(e) => return Reply::message(500, e),
        },
        _ => None,
    };
    let r = ctx.lcu.request(method, target, body.as_deref());
    let content_type = r.content_type.clone().unwrap_or_else(|| JSON.to_string());

    if is_asset && r.status == 200 {
        ctx.assets.put(target, &content_type, &r.body);
        return Reply::bytes(200, &content_type, r.body).cached();
    }
    if method != "GET" {
        ctx.state.invalidate();
        // log every write so failures can be diagnosed from server.log
        log!("{method} {target} {} -> {} {}", snippet(body.as_deref().unwrap_or_default(), 200), r.status, snippet(&r.body, 300));
        log_action_result(ctx, target);
    }
    Reply::bytes(r.status, &content_type, r.body)
}

fn snippet(bytes: &[u8], max: usize) -> String {
    String::from_utf8_lossy(bytes).chars().take(max).collect()
}

// The client answers 204 to champ select writes even when it ignores them:
// a moment later, log what the action actually looks like.
fn log_action_result(ctx: &Arc<Ctx>, target: &str) {
    let Some(rest) = target.strip_prefix("/lol-champ-select/v1/session/actions/") else { return };
    let id: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if id.is_empty() {
        return;
    }
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        let session = ctx.lcu.json("GET", "/lol-champ-select/v1/session").unwrap_or_default();
        let action = session["actions"].as_array().into_iter().flatten().filter_map(|turn| turn.as_array()).flatten().find(|a| a["id"].to_string() == id);
        log!("  action {id} is now {} phase {}", action.map_or("null".to_string(), |a| a.to_string()), session["timer"]["phase"]);
    });
}

/// Champion, spell and rune images, kept in memory so the client is asked once.
#[derive(Default)]
pub struct AssetCache(Mutex<Assets>);

#[derive(Default)]
struct Assets {
    files: HashMap<String, (String, Arc<[u8]>)>,
    bytes: usize,
}

impl AssetCache {
    const MAX_BYTES: usize = 16 * 1024 * 1024;

    fn get(&self, target: &str) -> Option<(String, Vec<u8>)> {
        let assets = self.0.lock().unwrap_or_else(|e| e.into_inner());
        assets.files.get(target).map(|(content_type, body)| (content_type.clone(), body.to_vec()))
    }

    fn put(&self, target: &str, content_type: &str, body: &[u8]) {
        let mut assets = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if assets.bytes + body.len() > Self::MAX_BYTES {
            *assets = Assets::default();
        }
        if assets.files.insert(target.to_string(), (content_type.to_string(), body.into())).is_none() {
            assets.bytes += body.len();
        }
    }
}
