// The aggregated state the phone polls: one JSON with the game phase
// and whatever that phase needs (lobby, queue, ready check, champ select).
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::lcu::Lcu;

const MAX_AGE: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct StateCache(Mutex<Option<(Instant, Value)>>);

impl StateCache {
    /// Current state. Callers within 400 ms of each other share one answer.
    pub fn get(&self, lcu: &Lcu, auto_accept: bool) -> Value {
        let mut cache = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, state)) = cache.as_ref() {
            if at.elapsed() < MAX_AGE {
                return state.clone();
            }
        }
        let at = Instant::now();
        let state = build(lcu, auto_accept);
        *cache = Some((at, state.clone()));
        state
    }

    /// Something was changed in the client: the next get() asks again.
    pub fn invalidate(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// A match was found and the player has not answered yet.
pub fn ready_check_pending(state: &Value) -> bool {
    let rc = &state["readyCheck"];
    state["phase"] == "ReadyCheck" && rc["state"] == "InProgress" && rc["playerResponse"] == "None"
}

fn build(lcu: &Lcu, auto_accept: bool) -> Value {
    let mut s = json!({ "connected": false, "autoAccept": auto_accept });
    if !lcu.connected() {
        return s;
    }
    let Some(Value::String(phase)) = lcu.json("GET", "/lol-gameflow/v1/gameflow-phase") else { return s };
    s["connected"] = json!(true);
    match phase.as_str() {
        "Lobby" => {
            if let Some(lobby) = lcu.json("GET", "/lol-lobby/v2/lobby").and_then(lobby) {
                s["lobby"] = lobby;
            }
        }
        "Matchmaking" => s["search"] = lcu.json("GET", "/lol-matchmaking/v1/search").unwrap_or(Value::Null),
        "ReadyCheck" => s["readyCheck"] = lcu.json("GET", "/lol-matchmaking/v1/ready-check").unwrap_or(Value::Null),
        "ChampSelect" => champ_select(lcu, &mut s),
        _ => {}
    }
    s["phase"] = Value::String(phase);
    s
}

fn lobby(l: Value) -> Option<Value> {
    let cfg = l.get("gameConfig").filter(|c| c.is_object())?;
    let me = &l["localMember"];
    let position = |key: &str| me[key].as_str().filter(|p| !p.is_empty()).unwrap_or("UNSELECTED").to_string();
    Some(json!({
        "queueId": cfg["queueId"],
        "showPos": cfg["showPositionSelector"] == true,
        "canStart": l["canStartActivity"] == true,
        "isLeader": me["isLeader"] == true,
        "first": position("firstPositionPreference"),
        "second": position("secondPositionPreference"),
        "members": l["members"].as_array().map_or(0, Vec::len),
    }))
}

fn champ_select(lcu: &Lcu, s: &mut Value) {
    let (session, pickable, bannable) = std::thread::scope(|t| {
        let pickable = t.spawn(|| lcu.json("GET", "/lol-champ-select/v1/pickable-champion-ids"));
        let bannable = t.spawn(|| lcu.json("GET", "/lol-champ-select/v1/bannable-champion-ids"));
        let session = lcu.json("GET", "/lol-champ-select/v1/session");
        (session, pickable.join().ok().flatten(), bannable.join().ok().flatten())
    });
    let Some(session) = session else { return };
    // the timer is relative to the client's clock at the time it answered
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
    let timer = &session["timer"];
    let left = timer["adjustedTimeLeftInPhase"].as_f64().unwrap_or(0.0);
    let asked_at = timer["internalNowInEpochMs"].as_f64().filter(|t| *t != 0.0).unwrap_or(now);
    s["timeLeft"] = json!((left - (now - asked_at)).max(0.0));
    s["pickable"] = pickable.filter(|v| v.is_array()).unwrap_or_else(|| json!([]));
    s["bannable"] = bannable.filter(|v| v.is_array()).unwrap_or_else(|| json!([]));
    s["session"] = session;
}
