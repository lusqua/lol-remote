// The window on the PC: a QR code to scan with the phone, which opens
// LoL Remote already signed in (the PIN travels in the address, after the #),
// and the auto accept switch.
use std::cell::Cell;
use std::{mem, ptr};

use qrcodegen::{QrCode, QrCodeEcc};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{auto_accept, pairing, set_auto_accept, wide};

const CLASS: &str = "LoLRemoteQr";
const WIDTH: i32 = 340; // client area
const HEIGHT: i32 = 492;
const MARGIN: i32 = 20;
const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;

// the auto accept row: label on the left, switch on the right
const ROW_TOP: i32 = 444;
const ROW_BOTTOM: i32 = 476;
const SWITCH_W: i32 = 44;
const SWITCH_H: i32 = 24;

const GREEN: COLORREF = 0x0071BF2F; // 0x00BBGGRR
const GRAY: COLORREF = 0x00B8B0A8;
const LINE: COLORREF = 0x00E4E0DC;

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    // what the switch showed when it was last drawn
    static DRAWN: Cell<Option<bool>> = const { Cell::new(None) };
}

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
            // the phone can flip the switch too: keep an eye on it
            SetTimer(hwnd, 1, 1000, None);
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
}

/// The address, the PIN, the server status or a setting changed: draw again.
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
        WM_LBUTTONUP => {
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            if (ROW_TOP..ROW_BOTTOM).contains(&y) {
                if let Some(on) = auto_accept() {
                    set_auto_accept(!on);
                }
            }
            0
        }
        WM_TIMER => {
            if auto_accept() != DRAWN.get() {
                refresh();
            }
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
    let mut text = RECT { left: MARGIN, top: MARGIN + side + 10, right: WIDTH - MARGIN, bottom: ROW_TOP };
    DrawTextW(hdc, wide(&caption).as_ptr(), -1, &mut text, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);

    let on = auto_accept();
    DRAWN.set(on);
    if let Some(on) = on {
        fill(hdc, &RECT { left: MARGIN, top: ROW_TOP - 8, right: WIDTH - MARGIN, bottom: ROW_TOP - 7 }, LINE);
        let mut label = RECT { left: MARGIN, top: ROW_TOP, right: WIDTH - MARGIN - SWITCH_W, bottom: ROW_BOTTOM };
        DrawTextW(hdc, wide("Accept matches automatically").as_ptr(), -1, &mut label, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        draw_switch(hdc, WIDTH - MARGIN - SWITCH_W, (ROW_TOP + ROW_BOTTOM - SWITCH_H) / 2, on);
    }

    SelectObject(hdc, old);
    DeleteObject(font as HGDIOBJ);
}

unsafe fn fill(hdc: HDC, rc: &RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(hdc, rc, brush);
    DeleteObject(brush as HGDIOBJ);
}

// a pill with a white knob: green and to the right when on
unsafe fn draw_switch(hdc: HDC, left: i32, top: i32, on: bool) {
    let pill = CreateSolidBrush(if on { GREEN } else { GRAY });
    let old_brush = SelectObject(hdc, pill as HGDIOBJ);
    let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
    RoundRect(hdc, left, top, left + SWITCH_W + 1, top + SWITCH_H + 1, SWITCH_H, SWITCH_H);
    SelectObject(hdc, GetStockObject(WHITE_BRUSH));
    let knob = if on { left + SWITCH_W - SWITCH_H + 3 } else { left + 3 };
    Ellipse(hdc, knob, top + 3, knob + SWITCH_H - 5, top + SWITCH_H - 2);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
    DeleteObject(pill as HGDIOBJ);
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
