// LoL Remote: a tray app that serves a phone-friendly web UI and forwards
// commands to the League client's local API (LCU). One .exe, no runtime.
//
//   config      config.json (port, PIN, session secret, settings)
//   logger      server.log
//   lcu         finding and talking to the League client
//   state       the aggregated state the phone polls
//   automation  what runs on its own on the PC (auto accept)
//   server      the web server: UI files, login, settings, LCU proxy
//   tray        the tray icon, its menu and the QR code window
//   update      auto update from the GitHub releases
#![windows_subsystem = "windows"]

mod automation;
mod config;
mod lcu;
mod logger;
mod server;
mod state;
mod tray;
mod update;

use std::time::Duration;

fn main() {
    let dir = config::app_dir();

    // `LoLRemote.exe --headless`: server only, no tray icon (see server.log)
    if std::env::args().any(|a| a == "--headless") {
        logger::init(&dir);
        match server::start(&dir) {
            Ok(_server) => loop {
                std::thread::sleep(Duration::from_secs(3600));
            },
            Err(e) => {
                log!("could not start the server: {e}");
                std::process::exit(1);
            }
        }
    }

    tray::run(dir);
}
