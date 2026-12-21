// PIN login and the session cookie. After 5 wrong PINs an IP waits 1 minute.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_TRIES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);

pub enum Login {
    Ok,
    Wrong,
    Locked,
}

#[derive(Default)]
struct Tries {
    wrong: u32,
    locked_until: Option<Instant>,
}

#[derive(Default)]
pub struct Auth {
    tries: Mutex<HashMap<String, Tries>>,
}

impl Auth {
    pub fn login(&self, ip: &str, pin: &str, expected: &str) -> Login {
        let mut tries = self.tries.lock().unwrap_or_else(|e| e.into_inner());
        let t = tries.entry(ip.to_string()).or_default();
        if t.locked_until.is_some_and(|until| until > Instant::now()) {
            return Login::Locked;
        }
        if same(pin, expected) {
            tries.remove(ip);
            return Login::Ok;
        }
        t.wrong += 1;
        t.locked_until = None;
        if t.wrong >= MAX_TRIES {
            *t = Tries { wrong: 0, locked_until: Some(Instant::now() + LOCKOUT) };
        }
        Login::Wrong
    }
}

pub fn session_cookie(secret: &str) -> String {
    format!("lr={secret}; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000")
}

/// Whether the request's Cookie header carries the session secret.
pub fn has_session(cookies: Option<&str>, secret: &str) -> bool {
    cookies
        .into_iter()
        .flat_map(|c| c.split(';'))
        .filter_map(|c| c.trim().strip_prefix("lr="))
        .any(|value| same(value, secret))
}

// comparison that takes the same time wherever the first difference is
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && !a.is_empty() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
