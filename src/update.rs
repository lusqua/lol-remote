// Auto update: looks at the latest GitHub release and, when it is newer,
// downloads its LoLRemote.exe and puts it in place of the running one.
// The tray then restarts into it as soon as no match is being set up.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs};

use serde_json::Value;

use crate::config::{self, Config};
use crate::log;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const LATEST: &str = "https://api.github.com/repos/lusqua/lol-remote/releases/latest";
/// Downloads are only taken from this repository's releases.
const DOWNLOADS: &str = "https://github.com/lusqua/lol-remote/releases/download/";
const ASSET: &str = "LoLRemote.exe";
const MAX_SIZE: u64 = 50 * 1024 * 1024;
const FIRST_CHECK: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

pub enum Outcome {
    UpToDate,
    /// The new version is on disk: restart to run it.
    Installed(String),
    Failed(String),
    /// "autoUpdate": false in config.json, or a build run from the source tree.
    Disabled,
}

pub struct Updater(Sender<()>);

impl Updater {
    /// Checks right away, even with autoUpdate off.
    pub fn check_now(&self) {
        let _ = self.0.send(());
    }
}

/// Checks shortly after start and then every 6 hours, telling `notify`
/// how each check went (and whether it was asked for with check_now).
pub fn spawn(dir: PathBuf, notify: impl Fn(Outcome, bool) + Send + 'static) -> Updater {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        remove_previous();
        let mut asked = false;
        loop {
            let outcome = check(&dir, asked);
            if let Outcome::Failed(e) = &outcome {
                log!("update check failed: {e}");
            }
            let installed = matches!(outcome, Outcome::Installed(_));
            notify(outcome, asked);
            if installed {
                return; // nothing more to do until the restart
            }
            asked = match rx.recv_timeout(EVERY) {
                Ok(()) => true,
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
        }
    });
    Updater(tx)
}

/// Starts the .exe now on disk; the caller then quits.
pub fn relaunch() -> Result<(), String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).arg("--after-update").spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn check(dir: &Path, asked: bool) -> Outcome {
    let exe = match env::current_exe() {
        Ok(p) => p,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    // never replace a build that cargo will overwrite anyway
    if exe.parent() != Some(config::app_dir().as_path()) || (!asked && !Config::read(dir).auto_update) {
        return Outcome::Disabled;
    }
    let result = latest().and_then(|release| {
        let Some(release) = release else { return Ok(Outcome::UpToDate) };
        log!("updating from {VERSION} to {}", release.version);
        install(&exe, &download(&release)?)?;
        log!("version {} installed: waiting to restart", release.version);
        Ok(Outcome::Installed(release.version))
    });
    result.unwrap_or_else(Outcome::Failed)
}

struct Release {
    version: String,
    url: String,
    size: u64,
}

fn agent() -> Result<ureq::Agent, String> {
    let tls = native_tls::TlsConnector::new().map_err(|e| e.to_string())?;
    Ok(ureq::AgentBuilder::new().tls_connector(Arc::new(tls)).timeout(Duration::from_secs(300)).user_agent(&format!("LoLRemote/{VERSION}")).build())
}

/// The latest release, when it is newer than this program.
fn latest() -> Result<Option<Release>, String> {
    let body = agent()?.get(&latest_url()).set("Accept", "application/vnd.github+json").call().map_err(|e| e.to_string())?.into_string().map_err(|e| e.to_string())?;
    let json: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let version = json["tag_name"].as_str().ok_or("the latest release has no tag")?.trim_start_matches('v').to_string();
    if !newer(&version, VERSION) {
        return Ok(None);
    }
    let asset = json["assets"].as_array().into_iter().flatten().find(|a| a["name"] == ASSET).ok_or(format!("release {version} has no {ASSET}"))?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default().to_string();
    if !trusted(&url) {
        return Err(format!("unexpected download address: {url}"));
    }
    Ok(Some(Release { version, url, size: asset["size"].as_u64().unwrap_or(0) }))
}

fn download(release: &Release) -> Result<Vec<u8>, String> {
    let mut exe = Vec::new();
    let res = agent()?.get(&release.url).call().map_err(|e| e.to_string())?;
    res.into_reader().take(MAX_SIZE + 1).read_to_end(&mut exe).map_err(|e| e.to_string())?;
    if exe.len() as u64 != release.size || !exe.starts_with(b"MZ") {
        return Err(format!("the download of {} is incomplete or not a program", release.version));
    }
    Ok(exe)
}

// Windows lets a running .exe be renamed, not overwritten:
// the new one takes its name, the old one is deleted on the next start.
fn install(exe: &Path, new: &[u8]) -> Result<(), String> {
    let (incoming, previous) = (exe.with_extension("new"), exe.with_extension("old"));
    fs::write(&incoming, new).map_err(|e| format!("could not save the new version: {e}"))?;
    let _ = fs::remove_file(&previous);
    fs::rename(exe, &previous).map_err(|e| format!("could not replace the program: {e}"))?;
    if let Err(e) = fs::rename(&incoming, exe) {
        let _ = fs::rename(&previous, exe); // put the old one back
        return Err(format!("could not replace the program: {e}"));
    }
    Ok(())
}

fn remove_previous() {
    if let Ok(exe) = env::current_exe() {
        let _ = fs::remove_file(exe.with_extension("old"));
        let _ = fs::remove_file(exe.with_extension("new"));
    }
}

/// "0.10.0" is newer than "0.9.3".
fn newer(candidate: &str, current: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(candidate) > parts(current)
}

// Debug builds can be pointed at a fake release to test the whole update
// (LOLREMOTE_UPDATE_TEST=http://127.0.0.1:port/latest). Release builds cannot.
#[cfg(debug_assertions)]
fn latest_url() -> String {
    env::var("LOLREMOTE_UPDATE_TEST").unwrap_or_else(|_| LATEST.to_string())
}
#[cfg(debug_assertions)]
fn trusted(url: &str) -> bool {
    url.starts_with(DOWNLOADS) || env::var("LOLREMOTE_UPDATE_TEST").is_ok()
}
#[cfg(not(debug_assertions))]
fn latest_url() -> String {
    LATEST.to_string()
}
#[cfg(not(debug_assertions))]
fn trusted(url: &str) -> bool {
    url.starts_with(DOWNLOADS)
}
