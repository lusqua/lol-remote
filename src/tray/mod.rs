// The tray icon: green while the server runs, red when stopped.
// Left click shows the QR code and the auto accept switch, right click the menu.
// Plain Win32.
mod qr_window;

use std::cell::RefCell;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::{env, mem, ptr};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::server::{self, Server};
use crate::{log, logger};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WM_TRAY: u32 = WM_APP + 1;
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

const ID_QR: usize = 1;
const ID_URL: usize = 2;
const ID_PIN: usize = 3;
const ID_OPEN: usize = 4;
const ID_TOGGLE: usize = 5;
const ID_RESTART: usize = 6;
const ID_AUTOSTART: usize = 7;
const ID_QUIT: usize = 8;
const ID_AUTOACCEPT: usize = 9;

struct App {
    dir: PathBuf,
    server: Option<Server>,
    hwnd: HWND,
    icon_on: HICON,
    icon_off: HICON,
    taskbar_msg: u32,
}

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Address and PIN to show on the PC, while the server is running.
fn pairing() -> Option<(String, String)> {
    with_app(|a| a.server.as_ref().map(|s| (s.url(), s.pin()))).flatten()
}

/// Whether auto accept is on, while the server is running.
fn auto_accept() -> Option<bool> {
    with_app(|a| a.server.as_ref().map(Server::auto_accept)).flatten()
}

fn set_auto_accept(on: bool) {
    with_app(|a| {
        if let Some(s) = &a.server {
            s.set_auto_accept(on);
        }
    });
    qr_window::refresh();
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn msgbox(text: &str) {
    unsafe { MessageBoxW(ptr::null_mut(), wide(text).as_ptr(), wide("LoL Remote").as_ptr(), MB_OK | MB_ICONWARNING) };
}

// circle with a gold ring and a status-colored center
fn make_icon(rgb: (u8, u8, u8)) -> HICON {
    const N: usize = 32;
    let mut px = vec![0u8; N * N * 4];
    let mask = vec![0u8; N * N / 8];
    for y in 0..N {
        for x in 0..N {
            let d = ((x as f32 - 15.5).powi(2) + (y as f32 - 15.5).powi(2)).sqrt();
            let a = (15.0 - d + 0.5).clamp(0.0, 1.0);
            let t = (d - 10.5 + 0.5).clamp(0.0, 1.0); // 0 = center, 1 = ring
            let ring = (216.0, 169.0, 74.0);
            let mix = |c: u8, r: f32| (c as f32 * (1.0 - t) + r * t) as u8;
            let i = (y * N + x) * 4;
            px[i] = mix(rgb.2, ring.2);
            px[i + 1] = mix(rgb.1, ring.1);
            px[i + 2] = mix(rgb.0, ring.0);
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    unsafe { CreateIcon(GetModuleHandleW(ptr::null()), N as i32, N as i32, 1, 32, mask.as_ptr(), px.as_ptr()) }
}

impl App {
    fn start(&mut self) {
        if self.server.is_some() {
            return;
        }
        match server::start(&self.dir) {
            Ok(s) => {
                let text = format!("Running at {}\nPIN {}", s.url(), s.pin());
                self.server = Some(s);
                self.tray(NIM_MODIFY, Some(&text));
            }
            Err(e) => {
                log!("could not start the server: {e}");
                msgbox(&format!("Could not start the server ({e}).\nIs another copy of LoL Remote running, or is the port in use?"));
            }
        }
        qr_window::refresh();
    }

    fn stop(&mut self) {
        if let Some(s) = self.server.take() {
            s.stop();
            self.tray(NIM_MODIFY, None);
        }
        qr_window::refresh();
    }

    fn tray(&self, action: u32, balloon: Option<&str>) {
        let mut n: NOTIFYICONDATAW = unsafe { mem::zeroed() };
        n.cbSize = mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = self.hwnd;
        n.uID = 1;
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        n.uCallbackMessage = WM_TRAY;
        n.hIcon = if self.server.is_some() { self.icon_on } else { self.icon_off };
        let tip = match &self.server {
            Some(s) => format!("LoL Remote: running\n{}\nPIN {}", s.url(), s.pin()),
            None => "LoL Remote: stopped".to_string(),
        };
        let fill = |dst: &mut [u16], text: &str| {
            let room = dst.len() - 1; // keep the final 0
            for (d, c) in dst.iter_mut().zip(wide(text).iter().take(room)) {
                *d = *c;
            }
        };
        fill(&mut n.szTip, &tip);
        if let Some(text) = balloon {
            n.uFlags |= NIF_INFO;
            fill(&mut n.szInfo, text);
            fill(&mut n.szInfoTitle, "LoL Remote");
        }
        unsafe { Shell_NotifyIconW(action, &n) };
    }
}

fn reg(args: &[&str]) -> bool {
    Command::new("reg").args(args).creation_flags(CREATE_NO_WINDOW).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}
fn autostart_on() -> bool {
    reg(&["query", RUN_KEY, "/v", "LoLRemote"])
}
fn set_autostart(on: bool) {
    if on {
        let exe = env::current_exe().map(|p| format!("\"{}\"", p.display())).unwrap_or_default();
        reg(&["add", RUN_KEY, "/v", "LoLRemote", "/t", "REG_SZ", "/d", &exe, "/f"]);
    } else {
        reg(&["delete", RUN_KEY, "/v", "LoLRemote", "/f"]);
    }
}

fn copy_text(hwnd: HWND, text: &str) {
    let w = wide(text);
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if !h.is_null() {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(h);
                SetClipboardData(13, h as HANDLE); // CF_UNICODETEXT
            }
        }
        CloseClipboard();
    }
}

unsafe fn show_menu(hwnd: HWND) {
    // build the menu under a short borrow: TrackPopupMenu runs its own message loop
    let Some(server) = with_app(|a| a.server.as_ref().map(|s| (s.url(), s.pin(), s.port(), s.auto_accept()))) else { return };
    let running = server.is_some();
    let (url, pin, port, accepting) = server.unwrap_or_default();
    let menu = CreatePopupMenu();
    let add = |flags: u32, id: usize, text: &str| {
        AppendMenuW(menu, flags, id, wide(text).as_ptr());
    };
    let when_running = if running { 0 } else { MF_GRAYED };
    add(MF_STRING | MF_GRAYED, 0, if running { "● Running" } else { "○ Stopped" });
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    add(MF_STRING | when_running, ID_QR, "Show QR code");
    add(MF_STRING | when_running, ID_URL, &format!("Copy address: {url}"));
    add(MF_STRING | when_running, ID_PIN, &format!("Copy PIN: {pin}"));
    add(MF_STRING | when_running, ID_OPEN, "Open in browser");
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    add(MF_STRING | when_running | if accepting { MF_CHECKED } else { 0 }, ID_AUTOACCEPT, "Accept matches automatically");
    add(MF_STRING, ID_TOGGLE, if running { "Stop server" } else { "Start server" });
    add(MF_STRING, ID_RESTART, "Restart server");
    let auto = autostart_on();
    add(MF_STRING | if auto { MF_CHECKED } else { 0 }, ID_AUTOSTART, "Start with Windows");
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    add(MF_STRING, ID_QUIT, "Quit");

    let mut pt: POINT = mem::zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, ptr::null()) as usize;
    DestroyMenu(menu);

    match cmd {
        ID_QR => qr_window::show(),
        ID_URL => copy_text(hwnd, &url),
        ID_PIN => copy_text(hwnd, &pin),
        ID_OPEN => {
            let local = format!("http://127.0.0.1:{port}");
            ShellExecuteW(ptr::null_mut(), wide("open").as_ptr(), wide(&local).as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL);
        }
        ID_TOGGLE => {
            with_app(|a| if a.server.is_some() { a.stop() } else { a.start() });
        }
        ID_RESTART => {
            // also the way to apply a hand-edited config.json
            with_app(|a| {
                a.stop();
                a.start()
            });
        }
        ID_AUTOACCEPT => set_auto_accept(!accepting),
        ID_AUTOSTART => set_autostart(!auto),
        ID_QUIT => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            match (lp as u32) & 0xFFFF {
                WM_LBUTTONUP => qr_window::show(),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            with_app(|a| {
                a.stop();
                a.tray(NIM_DELETE, None);
            });
            PostQuitMessage(0);
            0
        }
        _ => {
            // Explorer restarted: add the icon again
            if with_app(|a| (a.taskbar_msg == msg).then(|| a.tray(NIM_ADD, None))).flatten().is_some() {
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

pub fn run(dir: PathBuf) {
    unsafe {
        CreateMutexW(ptr::null(), 1, wide("LoLRemoteTraySingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            msgbox("LoL Remote is already open: look for the icon next to the clock.");
            return;
        }
        logger::init(&dir);

        let hinst = GetModuleHandleW(ptr::null());
        let class = wide("LoLRemoteTray");
        let mut wc: WNDCLASSW = mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("LoL Remote").as_ptr(), 0, 0, 0, 0, 0, ptr::null_mut(), ptr::null_mut(), hinst, ptr::null());
        qr_window::register(hinst);

        let mut app = App {
            dir,
            server: None,
            hwnd,
            icon_on: make_icon((47, 191, 113)),
            icon_off: make_icon((229, 72, 77)),
            taskbar_msg: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        };
        app.tray(NIM_ADD, None);
        app.start();
        APP.with(|a| *a.borrow_mut() = Some(app));

        let mut msg: MSG = mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
