// A small window with a QR code: scan it with the phone to open LoL Remote
// already signed in (the PIN travels in the address, after the #).
use std::cell::Cell;
use std::{mem, ptr};

use qrcodegen::{QrCode, QrCodeEcc};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{pairing, wide};

const CLASS: &str = "LoLRemoteQr";
const WIDTH: i32 = 340; // client area
const HEIGHT: i32 = 440;
const MARGIN: i32 = 20;
const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;

thread_local! { static WINDOW: Cell<HWND> = const { Cell::new(ptr::null_mut()) }; }

pub unsafe fn register(hinst: HINSTANCE) {
    let class = wide(CLASS);
    let mut wc: WNDCLASSW = mem::zeroed();
    wc.lpfnWndProc = Some(wndproc);
    wc.hInstance = hinst;
    wc.lpszClassName = class.as_ptr();
    wc.hCursor = LoadCursorW(ptr::null_mut(), IDC_ARROW);
    wc.hIcon = LoadIconW(hinst, 1 as *const u16); // the .exe's own icon
    RegisterClassW(&wc);
}

/// Opens the window, or brings it to the front.
pub fn show() {
    unsafe {
        let mut hwnd = WINDOW.get();
        if hwnd.is_null() {
            let mut rc = RECT { left: 0, top: 0, right: WIDTH, bottom: HEIGHT };
            AdjustWindowRect(&mut rc, STYLE, 0);
            let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
            let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) / 2);
            hwnd = CreateWindowExW(0, wide(CLASS).as_ptr(), wide("LoL Remote").as_ptr(), STYLE, x, y, w, h, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null());
            WINDOW.set(hwnd);
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
}

/// The address, the PIN or the server status changed: draw again.
pub fn refresh() {
    let hwnd = WINDOW.get();
    if !hwnd.is_null() {
        unsafe { InvalidateRect(hwnd, ptr::null(), 1) };
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint(hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_DESTROY => {
            WINDOW.set(ptr::null_mut());
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn paint(hdc: HDC) {
    let all = RECT { left: 0, top: 0, right: WIDTH, bottom: HEIGHT };
    FillRect(hdc, &all, GetStockObject(WHITE_BRUSH) as HBRUSH);

    let side = WIDTH - 2 * MARGIN;
    let caption = match pairing() {
        Some((url, pin)) => {
            if let Ok(qr) = QrCode::encode_text(&format!("{url}/#pin={pin}"), QrCodeEcc::Medium) {
                draw_qr(hdc, &qr, MARGIN, MARGIN, side);
            }
            format!("Scan with your phone's camera\n(same Wi-Fi network)\n\n{url}\nPIN {pin}")
        }
        None => "The server is stopped.\n\nRight-click the tray icon to start it.".to_string(),
    };

    let font = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
    let old = SelectObject(hdc, font as HGDIOBJ);
    SetBkMode(hdc, TRANSPARENT as _);
    let mut text = RECT { left: MARGIN, top: MARGIN + side + 12, right: WIDTH - MARGIN, bottom: HEIGHT };
    DrawTextW(hdc, wide(&caption).as_ptr(), -1, &mut text, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
    SelectObject(hdc, old);
    DeleteObject(font as HGDIOBJ);
}

// black squares on the white background, centered in a side x side box
unsafe fn draw_qr(hdc: HDC, qr: &QrCode, left: i32, top: i32, side: i32) {
    let n = qr.size();
    let cell = side / n;
    let pad = (side - cell * n) / 2;
    let black = GetStockObject(BLACK_BRUSH) as HBRUSH;
    for y in 0..n {
        for x in 0..n {
            if qr.get_module(x, y) {
                let (l, t) = (left + pad + x * cell, top + pad + y * cell);
                FillRect(hdc, &RECT { left: l, top: t, right: l + cell, bottom: t + cell }, black);
            }
        }
    }
}
