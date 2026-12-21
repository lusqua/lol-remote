// Client for the League client's local API (LCU): HTTPS on 127.0.0.1,
// with the port and password the client writes to its lockfile.
mod discovery;

use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use discovery::{Creds, Discovery};

pub struct Response {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

impl Response {
    fn unavailable(message: &str) -> Response {
        Response { status: 503, content_type: None, body: format!(r#"{{"message":"{message}"}}"#).into_bytes() }
    }
}

pub struct Lcu {
    agent: ureq::Agent,
    discovery: Discovery,
    creds: Mutex<Option<Creds>>,
}

impl Lcu {
    pub fn new(league_path: &str) -> Lcu {
        // the client uses a self-signed certificate
        let tls = native_tls::TlsConnector::builder().danger_accept_invalid_certs(true).danger_accept_invalid_hostnames(true).build();
        let mut agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(6)).redirects(0);
        if let Ok(tls) = tls {
            agent = agent.tls_connector(Arc::new(tls));
        }
        Lcu { agent: agent.build(), discovery: Discovery::new(league_path), creds: Mutex::new(None) }
    }

    fn creds(&self) -> Option<Creds> {
        let mut c = self.creds.lock().unwrap_or_else(|e| e.into_inner());
        if c.is_none() {
            *c = self.discovery.find();
        }
        c.clone()
    }

    pub fn connected(&self) -> bool {
        self.creds().is_some()
    }

    pub fn request(&self, method: &str, path: &str, body: Option<&[u8]>) -> Response {
        let Some(c) = self.creds() else { return Response::unavailable("League client not found") };
        let req = self
            .agent
            .request(method, &format!("https://127.0.0.1:{}{path}", c.port))
            .set("Authorization", &c.auth)
            .set("Accept", "application/json");
        let res = match body {
            Some(b) if !b.is_empty() => req.set("Content-Type", "application/json").send_bytes(b),
            _ if matches!(method, "POST" | "PUT" | "PATCH") => req.send_bytes(&[]),
            _ => req.call(),
        };
        let read = match res {
            // 4xx and 5xx are answers like any other: pass them on
            Ok(r) | Err(ureq::Error::Status(_, r)) => {
                let status = r.status();
                let content_type = r.header("content-type").map(str::to_string);
                let mut body = Vec::new();
                r.into_reader().read_to_end(&mut body).ok().map(|_| Response { status, content_type, body })
            }
            Err(_) => None,
        };
        read.unwrap_or_else(|| {
            // client closed or restarted: read the lockfile again next time
            *self.creds.lock().unwrap_or_else(|e| e.into_inner()) = None;
            Response::unavailable("No response from the League client")
        })
    }

    /// GET-style helper: the parsed body of a 2xx answer, otherwise None.
    pub fn json(&self, method: &str, path: &str) -> Option<Value> {
        let r = self.request(method, path, None);
        if !(200..300).contains(&r.status) {
            return None;
        }
        if r.body.is_empty() {
            return Some(Value::Object(Default::default()));
        }
        serde_json::from_slice(&r.body).ok()
    }
}
