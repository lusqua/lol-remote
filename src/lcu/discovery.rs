// Finds the League client: reads the lockfile from the usual install folders,
// or from wherever the running LeagueClientUx.exe lives.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::{fs, mem};

use base64::Engine;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};

#[derive(Clone)]
pub struct Creds {
    pub port: u16,
    pub auth: String,
}

pub struct Discovery {
    dirs: Mutex<Vec<PathBuf>>,
    last_process_lookup: Mutex<Option<Instant>>,
}

impl Discovery {
    pub fn new(league_path: &str) -> Discovery {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if !league_path.is_empty() {
            dirs.push(league_path.into());
        }
        dirs.extend(["C", "D", "E", "F"].map(|d| PathBuf::from(format!(r"{d}:\Riot Games\League of Legends"))));
        Discovery { dirs: Mutex::new(dirs), last_process_lookup: Mutex::new(None) }
    }

    pub fn find(&self) -> Option<Creds> {
        let mut dirs = self.dirs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = dirs.iter().find_map(|d| read_lockfile(d)) {
            return Some(c);
        }
        // not in the usual folders: ask the running client, at most every 5 s
        let mut last = self.last_process_lookup.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return None;
        }
        *last = Some(Instant::now());
        let dir = client_dir()?;
        if !dirs.contains(&dir) {
            dirs.push(dir.clone());
        }
        read_lockfile(&dir)
    }
}

// lockfile: name:pid:port:password:protocol
fn read_lockfile(dir: &Path) -> Option<Creds> {
    let text = fs::read_to_string(dir.join("lockfile")).ok()?;
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() < 5 {
        return None;
    }
    let token = base64::engine::general_purpose::STANDARD.encode(format!("riot:{}", parts[3]));
    Some(Creds { port: parts[2].parse().ok()?, auth: format!("Basic {token}") })
}

// folder of the running LeagueClientUx.exe
fn client_dir() -> Option<PathBuf> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut found = None;
        let mut e: PROCESSENTRY32W = mem::zeroed();
        e.dwSize = mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e);
        while more != 0 && found.is_none() {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case("LeagueClientUx.exe") {
                found = process_path(e.th32ProcessID).and_then(|p| p.parent().map(Path::to_path_buf));
            }
            more = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
        found
    }
}

unsafe fn process_path(pid: u32) -> Option<PathBuf> {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
    CloseHandle(h);
    ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}
