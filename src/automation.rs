// Things LoL Remote does on its own, here on the PC, so they work even with
// the phone locked. Once a second, each enabled automation looks at the
// current state and acts on it. New ones (auto ban, auto pick...) go here:
// a setting in config.rs, a function below, a line in tick().
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::server::Ctx;
use crate::state;

pub fn run(ctx: Arc<Ctx>) {
    while !ctx.stopped() {
        tick(&ctx);
        for _ in 0..4 {
            if ctx.stopped() {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn tick(ctx: &Ctx) {
    let cfg = ctx.config();
    if !cfg.auto_accept {
        return; // nothing enabled: leave the client alone
    }
    let state = ctx.current_state();
    if cfg.auto_accept {
        auto_accept(ctx, &state);
    }
}

fn auto_accept(ctx: &Ctx, state: &Value) {
    if state::ready_check_pending(state) {
        ctx.lcu.request("POST", "/lol-matchmaking/v1/ready-check/accept", None);
        ctx.state.invalidate();
    }
}
