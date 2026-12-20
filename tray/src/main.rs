// LoL Remote: tray icon that starts the server (node server.js) hidden
// and shows whether it is running. Plain Win32, no runtime.
#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::ffi::c_void;
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use std::{env, fs, mem, ptr};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WM_TRAY: u32 = WM_APP + 1;
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

const ID_URL: usize = 1;
const ID_PIN: usize = 2;
const ID_OPEN: usize = 3;
const ID_TOGGLE: usize = 4;
const ID_RESTART: usize = 5;
const ID_AUTOSTART: usize = 6;
const ID_QUIT: usize = 7;

struct App {
    dir: PathBuf,
    child: Option<Child>,
    running: bool,
    wanted: bool, // the user wants the server up
    hwnd: HWND,
    icon_on: HICON,
    icon_off: HICON,
    port: u16,
    pin: String,
    job: HANDLE,
    taskbar_msg: u32,
}

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn msgbox(text: &str) {
    unsafe { MessageBoxW(ptr::null_mut(), wide(text).as_ptr(), wide("LoL Remote").as_ptr(), MB_OK | MB_ICONWARNING) };
}

// value of a simple config.json key ("port": 8765 / "pin": "123456")
fn cfg_value(json: &str, key: &str) -> Option<String> {
    let i = json.find(&format!("\"{key}\""))?;
    let rest = json[i + key.len() + 2..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find(|c| c == ',' || c == '\n' || c == '}').unwrap_or(rest.len());
    Some(rest[..end].trim().trim_matches('"').to_string())
}

fn local_ip() -> String {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("8.8.8.8:80").and_then(|_| s.local_addr()))
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

// circle with a gold ring and a status-colored center
fn make_icon(rgb: (u8, u8, u8)) -> HICON {
    const N: usize = 32;
    let mut px = vec![0u8; N * N * 4];
    let mask = vec![0u8; N * N / 8];
    for y in 0..N {
        for x in 0..N {
            let d = (((x as f32 - 15.5).powi(2) + (y as f32 - 15.5).powi(2)) as f32).sqrt();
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
    fn url(&self) -> String {
        format!("http://{}:{}", local_ip(), self.port)
    }

    fn read_cfg(&mut self) {
        if let Ok(j) = fs::read_to_string(self.dir.join("config.json")) {
            if let Some(p) = cfg_value(&j, "port").and_then(|v| v.parse().ok()) {
                self.port = p;
            }
            if let Some(p) = cfg_value(&j, "pin") {
                self.pin = p;
            }
        }
    }

    fn port_open(&self) -> bool {
        TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], self.port)), Duration::from_millis(200)).is_ok()
    }

    fn start(&mut self) {
        self.wanted = true;
        if let Some(c) = self.child.as_mut() {
            if matches!(c.try_wait(), Ok(None)) {
                return; // already running
            }
        }
        self.child = None;
        if self.port_open() {
            return; // another process (e.g. start.bat) is already serving
        }
        let mut cmd = Command::new("node");
        cmd.arg("server.js").current_dir(&self.dir).creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null());
        match fs::File::create(self.dir.join("server.log")).and_then(|f| f.try_clone().map(|g| (f, g))) {
            Ok((f, g)) => {
                cmd.stdout(f).stderr(g);
            }
            Err(_) => {
                cmd.stdout(Stdio::null()).stderr(Stdio::null());
            }
        }
        match cmd.spawn() {
            Ok(c) => {
                // the job object makes sure node dies together with this app
                unsafe { AssignProcessToJobObject(self.job, c.as_raw_handle() as HANDLE) };
                self.child = Some(c);
            }
            Err(e) => {
                self.wanted = false;
                msgbox(&format!("Could not start Node.js: {e}"));
            }
        }
    }

    fn stop(&mut self) {
        self.wanted = false;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn nid(&self) -> NOTIFYICONDATAW {
        let mut n: NOTIFYICONDATAW = unsafe { mem::zeroed() };
        n.cbSize = mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = self.hwnd;
        n.uID = 1;
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        n.uCallbackMessage = WM_TRAY;
        n.hIcon = if self.running { self.icon_on } else { self.icon_off };
        let tip = if self.running {
            format!("LoL Remote: running\n{}\nPIN {}", self.url(), self.pin)
        } else {
            "LoL Remote: stopped".to_string()
        };
        for (i, c) in wide(&tip).iter().take(127).enumerate() {
            n.szTip[i] = *c;
        }
        n
    }

    fn tray(&self, action: u32, balloon: Option<&str>) {
        let mut n = self.nid();
        if let Some(text) = balloon {
            n.uFlags |= NIF_INFO;
            for (i, c) in wide(text).iter().take(255).enumerate() {
                n.szInfo[i] = *c;
            }
            for (i, c) in wide("LoL Remote").iter().take(63).enumerate() {
                n.szInfoTitle[i] = *c;
            }
        }
        unsafe { Shell_NotifyIconW(action, &n) };
    }

    // checks the status and updates the icon when it changes
    fn refresh(&mut self) {
        if let Some(c) = self.child.as_mut() {
            if !matches!(c.try_wait(), Ok(None)) {
                self.child = None;
            }
        }
        let now = self.port_open();
        if now != self.running {
            self.running = now;
            if now {
                self.read_cfg();
                let text = format!("Running at {}\nPIN {}", self.url(), self.pin);
                self.tray(NIM_MODIFY, Some(&text));
            } else {
                self.tray(NIM_MODIFY, if self.wanted { Some("The server stopped.") } else { None });
            }
        }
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

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

unsafe fn show_menu(hwnd: HWND) {
    // build the menu under a short borrow: TrackPopupMenu runs its own message loop
    let Some((running, wanted, url, pin)) = with_app(|a| (a.running, a.wanted, a.url(), a.pin.clone())) else { return };
    let menu = CreatePopupMenu();
    let add = |flags: u32, id: usize, text: &str| {
        AppendMenuW(menu, flags, id, wide(text).as_ptr());
    };
    add(MF_STRING | MF_GRAYED, 0, if running { "● Running" } else { "○ Stopped" });
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    add(MF_STRING, ID_URL, &format!("Copy address: {url}"));
    add(MF_STRING, ID_PIN, &format!("Copy PIN: {pin}"));
    add(MF_STRING | if running { 0 } else { MF_GRAYED }, ID_OPEN, "Open in browser");
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    add(MF_STRING, ID_TOGGLE, if running || wanted { "Stop server" } else { "Start server" });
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
        ID_URL => copy_text(hwnd, &url),
        ID_PIN => copy_text(hwnd, &pin),
        ID_OPEN => {
            let local = with_app(|a| format!("http://127.0.0.1:{}", a.port)).unwrap_or_default();
            ShellExecuteW(ptr::null_mut(), wide("open").as_ptr(), wide(&local).as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL);
        }
        ID_TOGGLE => {
            with_app(|a| {
                if a.running || a.wanted {
                    if a.child.is_none() && a.running {
                        msgbox("The server was started from another window (start.bat). Close that window to stop it.");
                    }
                    a.stop()
                } else {
                    a.start()
                }
            });
        }
        ID_RESTART => {
            with_app(|a| {
                a.stop();
                a.start()
            });
        }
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
            let ev = (lp as u32) & 0xFFFF;
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                show_menu(hwnd);
            }
            0
        }
        WM_TIMER => {
            with_app(|a| a.refresh());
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

fn main() {
    unsafe {
        CreateMutexW(ptr::null(), 1, wide("LoLRemoteTraySingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            msgbox("LoL Remote is already open: look for the icon next to the clock.");
            return;
        }

        // server folder: the .exe's own, or one above it (when run from target\release)
        let mut dir = env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default();
        while !dir.join("server.js").exists() {
            if !dir.pop() {
                msgbox("Could not find server.js. Keep LoLRemote.exe in the lol-remote folder.");
                return;
            }
        }

        let hinst = GetModuleHandleW(ptr::null());
        let class = wide("LoLRemoteTray");
        let mut wc: WNDCLASSW = mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("LoL Remote").as_ptr(), 0, 0, 0, 0, 0, ptr::null_mut(), ptr::null_mut(), hinst, ptr::null());

        let job = CreateJobObjectW(ptr::null(), ptr::null());
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const c_void, mem::size_of_val(&info) as u32);

        let mut app = App {
            dir,
            child: None,
            running: false,
            wanted: true,
            hwnd,
            icon_on: make_icon((47, 191, 113)),
            icon_off: make_icon((229, 72, 77)),
            port: 8765,
            pin: String::new(),
            job,
            taskbar_msg: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        };
        app.read_cfg();
        app.tray(NIM_ADD, None);
        app.start();
        APP.with(|a| *a.borrow_mut() = Some(app));

        SetTimer(hwnd, 1, 2000, None);
        let mut msg: MSG = mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
