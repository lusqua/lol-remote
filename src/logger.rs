// server.log: started fresh on every run.
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use windows_sys::Win32::System::SystemInformation::GetSystemTime;

static FILE: Mutex<Option<File>> = Mutex::new(None);

pub fn init(dir: &Path) {
    *FILE.lock().unwrap_or_else(|e| e.into_inner()) = File::create(dir.join("server.log")).ok();
}

pub fn write(msg: &str) {
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetSystemTime(&mut t);
        t
    };
    if let Some(f) = FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z {msg}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        );
    }
}

#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::logger::write(&format!($($arg)*)) };
}
