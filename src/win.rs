//! Finestra Windows nativa, senza dipendenze esterne.
//! Apre senza prendere il focus e si mette dietro le altre finestre,
//! così un controllo automatico non disturba chi sta lavorando.

use std::ffi::c_void;
use std::ptr::null_mut;

pub type Hwnd = *mut c_void;
pub type Hdc = *mut c_void;
pub type Hinstance = *mut c_void;

const WS_POPUP: u32 = 0x8000_0000;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const CW_USEDEFAULT: i32 = 0x8000_0000u32 as i32;
const SW_SHOWNOACTIVATE: i32 = 4;
const SW_SHOW: i32 = 5;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SWP_NOOWNERZORDER: u32 = 0x0200;
const GWL_STYLE: i32 = -16;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const HWND_TOP: isize = 0;
const PM_REMOVE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_QUIT: u32 = 0x0012;
const SRCCOPY: u32 = 0x00CC_0020;
const HWND_BOTTOM: isize = 1;

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: Hinstance,
    h_icon: *mut c_void,
    h_cursor: *mut c_void,
    hbr_background: *mut c_void,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: *mut c_void,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: [i32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MonitorInfo {
    cb_size: u32,
    rc_monitor: Rect,
    rc_work: Rect,
    dw_flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct XInputGamepad {
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    thumb_lx: i16,
    thumb_ly: i16,
    thumb_rx: i16,
    thumb_ry: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct XInputState {
    packet_number: u32,
    gamepad: XInputGamepad,
}

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 3],
}

#[link(name = "user32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Hinstance;
    fn RegisterClassExW(wc: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: *mut c_void,
        instance: Hinstance,
        param: *mut c_void,
    ) -> Hwnd;
    fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
    fn SetWindowPos(hwnd: Hwnd, after: isize, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn PostQuitMessage(code: i32);
    fn GetDC(hwnd: Hwnd) -> Hdc;
    fn ReleaseDC(hwnd: Hwnd, dc: Hdc) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn SetWindowTextW(hwnd: Hwnd, text: *const u16) -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    fn GetWindowLongW(hwnd: Hwnd, index: i32) -> i32;
    fn SetWindowLongW(hwnd: Hwnd, index: i32, new_long: i32) -> i32;
    fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> *mut c_void;
    fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const std::ffi::c_char) -> *const c_void;
}

#[link(name = "gdi32")]
extern "system" {
    fn StretchDIBits(
        dc: Hdc,
        x_dest: i32,
        y_dest: i32,
        w_dest: i32,
        h_dest: i32,
        x_src: i32,
        y_src: i32,
        w_src: i32,
        h_src: i32,
        bits: *const c_void,
        info: *const BitmapInfo,
        usage: u32,
        rop: u32,
    ) -> i32;
}

unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct Window {
    pub hwnd: Hwnd,
    pub width: i32,
    pub height: i32,
    fullscreen: bool,
    saved_style: i32,
    saved_rect: Rect,
}

type FnXInputGetState = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

fn xinput_get_state_fn() -> Option<FnXInputGetState> {
    static FN: std::sync::OnceLock<Option<FnXInputGetState>> = std::sync::OnceLock::new();
    *FN.get_or_init(|| unsafe {
        for dll in ["xinput1_4.dll", "xinput9_1_0.dll"] {
            let w = wide(dll);
            let h = LoadLibraryW(w.as_ptr());
            if !h.is_null() {
                let p = GetProcAddress(h, c"XInputGetState".as_ptr());
                if !p.is_null() {
                    return Some(std::mem::transmute::<*const c_void, FnXInputGetState>(p));
                }
            }
        }
        None
    })
}

/// Polls keyboard and optional Windows XInput gamepad onto the Dreamcast Maple pad.
pub fn poll_pad_from_input(pad: &mut crate::dc::mem::Pad, gamepad_enabled: bool, deadzone_pct: u8) {
    poll_pad_from_keyboard(pad);
    if !gamepad_enabled {
        return;
    }
    let Some(get_state) = xinput_get_state_fn() else {
        return;
    };
    let mut st = XInputState::default();
    if unsafe { get_state(0, &mut st) } != 0 {
        return;
    }
    let gp = st.gamepad;
    // XInput button bitmasks -> Dreamcast Maple bits
    if gp.buttons & 0x0001 != 0 { pad.buttons |= 0x0010; } // DPAD_UP
    if gp.buttons & 0x0002 != 0 { pad.buttons |= 0x0020; } // DPAD_DOWN
    if gp.buttons & 0x0004 != 0 { pad.buttons |= 0x0040; } // DPAD_LEFT
    if gp.buttons & 0x0008 != 0 { pad.buttons |= 0x0080; } // DPAD_RIGHT
    if gp.buttons & 0x0010 != 0 { pad.buttons |= 0x0008; } // START
    if gp.buttons & 0x1000 != 0 { pad.buttons |= 0x0004; } // A
    if gp.buttons & 0x2000 != 0 { pad.buttons |= 0x0002; } // B
    if gp.buttons & 0x4000 != 0 { pad.buttons |= 0x0400; } // X
    if gp.buttons & 0x8000 != 0 { pad.buttons |= 0x0200; } // Y

    if gp.right_trigger > pad.right_trigger {
        pad.right_trigger = gp.right_trigger;
    }
    if gp.left_trigger > pad.left_trigger {
        pad.left_trigger = gp.left_trigger;
    }
    let dz = (deadzone_pct.clamp(5, 45) as f32 / 100.0) * 32767.0;
    let map_axis = |v: i16, invert: bool| -> Option<u8> {
        let f = v as f32;
        if f.abs() < dz {
            return None;
        }
        let norm = ((f.abs() - dz) / (32767.0 - dz)).clamp(0.0, 1.0) * f.signum();
        let signed = if invert { -norm } else { norm };
        Some(((signed * 127.0 + 128.0).round() as i32).clamp(0, 255) as u8)
    };
    if let Some(jx) = map_axis(gp.thumb_lx, false) {
        pad.joy_x = jx;
    }
    if let Some(jy) = map_axis(gp.thumb_ly, true) {
        pad.joy_y = jy;
    }
    pad.connected = true;
}

/// Un tasto virtuale è premuto in questo momento (GetAsyncKeyState).
pub fn key_down(key: i32) -> bool {
    unsafe { GetAsyncKeyState(key) as u16 & 0x8000 != 0 }
}

/// Maps Windows keyboard state onto Dreamcast Maple controller bits
/// (verified against `flyinghead/flycast/core/input/gamepad.h`, GPL-2.0).
pub fn poll_pad_from_keyboard(pad: &mut crate::dc::mem::Pad) {
    let mut buttons: u16 = 0;
    if key_down(0x0D) {
        buttons |= 0x0008; // Enter -> START
    }
    if key_down(0x5A) || key_down(0x20) {
        buttons |= 0x0004; // Z / Space -> A
    }
    if key_down(0x58) || key_down(0x08) {
        buttons |= 0x0002; // X / Backspace -> B
    }
    if key_down(0x41) {
        buttons |= 0x0400; // A -> X
    }
    if key_down(0x53) {
        buttons |= 0x0200; // S -> Y
    }
    let up = key_down(0x26);
    let down = key_down(0x28);
    let left = key_down(0x25);
    let right = key_down(0x27);
    if up {
        buttons |= 0x0010;
    }
    if down {
        buttons |= 0x0020;
    }
    if left {
        buttons |= 0x0040;
    }
    if right {
        buttons |= 0x0080;
    }
    pad.buttons = buttons;
    pad.joy_x = if left && !right {
        0
    } else if right && !left {
        255
    } else {
        128
    };
    pad.joy_y = if up && !down {
        0
    } else if down && !up {
        255
    } else {
        128
    };
    pad.right_trigger = if key_down(0x57) || key_down(0xA1) { 255 } else { 0 };
    pad.left_trigger = if key_down(0x51) || key_down(0xA0) { 255 } else { 0 };
    pad.connected = true;
}

impl Window {
    /// Apre la finestra; se `background` è true non ruba il focus.
    pub fn open(title: &str, width: i32, height: i32, background: bool) -> Option<Window> {
        unsafe {
            let instance = GetModuleHandleW(null_mut());
            let class = wide("SegagtRecompWindow");
            let wc = WndClassExW {
                cb_size: std::mem::size_of::<WndClassExW>() as u32,
                style: 0,
                lpfn_wnd_proc: wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: instance,
                h_icon: null_mut(),
                h_cursor: null_mut(),
                hbr_background: null_mut(),
                lpsz_menu_name: null_mut(),
                lpsz_class_name: class.as_ptr(),
                h_icon_sm: null_mut(),
            };
            RegisterClassExW(&wc);
            let title_w = wide(title);
            let (ex, style, x, y, show_cmd) = if background {
                (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, WS_POPUP | WS_VISIBLE, 0, 0, SW_SHOWNOACTIVATE)
            } else {
                (0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, CW_USEDEFAULT, CW_USEDEFAULT, SW_SHOW)
            };
            let hwnd = CreateWindowExW(
                ex,
                class.as_ptr(),
                title_w.as_ptr(),
                style,
                x,
                y,
                width,
                height,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if hwnd.is_null() {
                return None;
            }
            ShowWindow(hwnd, show_cmd);
            if background {
                SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            Some(Window {
                hwnd,
                width,
                height,
                fullscreen: false,
                saved_style: style as i32,
                saved_rect: Rect { left: 0, top: 0, right: width, bottom: height },
            })
        }
    }

    /// Toggles borderless fullscreen mode on the monitor containing this window.
    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        if self.fullscreen == fullscreen || self.hwnd.is_null() {
            return;
        }
        unsafe {
            if fullscreen {
                self.saved_style = GetWindowLongW(self.hwnd, GWL_STYLE);
                let _ = GetWindowRect(self.hwnd, &mut self.saved_rect);
                let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MonitorInfo {
                    cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                    rc_monitor: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
                    rc_work: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
                    dw_flags: 0,
                };
                if GetMonitorInfoW(mon, &mut mi) != 0 {
                    let r = mi.rc_monitor;
                    SetWindowLongW(self.hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as i32);
                    SetWindowPos(
                        self.hwnd,
                        HWND_TOP,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                    );
                }
            } else {
                let r = self.saved_rect;
                SetWindowLongW(self.hwnd, GWL_STYLE, self.saved_style);
                SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    r.left,
                    r.top,
                    (r.right - r.left).max(640),
                    (r.bottom - r.top).max(480),
                    SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                );
            }
        }
        self.fullscreen = fullscreen;
    }

    pub fn raw_hwnd(&self) -> *mut c_void {
        self.hwnd
    }

    pub fn set_title(&self, text: &str) {
        let w = wide(text);
        unsafe { SetWindowTextW(self.hwnd, w.as_ptr()) };
    }

    /// Svuota la coda dei messaggi. Ritorna true se la finestra è stata chiusa.
    pub fn pump(&self) -> bool {
        unsafe {
            let mut msg: Msg = std::mem::zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return true;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        false
    }

    /// Disegna un framebuffer 32bpp (0x00RRGGBB) adattandolo alla finestra
    /// e centrandolo, senza deformarlo.
    pub fn present(&self, pixels: &[u32], src_w: i32, src_h: i32) {
        if src_w <= 0 || src_h <= 0 || pixels.is_empty() {
            return;
        }
        let mut rc = Rect {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        };
        let (win_w, win_h) = unsafe {
            if GetClientRect(self.hwnd, &mut rc) != 0 && rc.right > rc.left && rc.bottom > rc.top {
                (rc.right - rc.left, rc.bottom - rc.top)
            } else {
                (self.width, self.height)
            }
        };
        let scale = (win_w as f32 / src_w as f32).min(win_h as f32 / src_h as f32);
        let dst_w = (src_w as f32 * scale) as i32;
        let dst_h = (src_h as f32 * scale) as i32;
        let dst_x = (win_w - dst_w) / 2;
        let dst_y = (win_h - dst_h) / 2;
        let info = BitmapInfo {
            header: BitmapInfoHeader {
                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                bi_width: src_w,
                bi_height: -src_h,
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: 0,
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            colors: [0; 3],
        };
        unsafe {
            let dc = GetDC(self.hwnd);
            if dc.is_null() {
                return;
            }
            StretchDIBits(
                dc,
                dst_x,
                dst_y,
                dst_w,
                dst_h,
                0,
                0,
                src_w,
                src_h,
                pixels.as_ptr() as *const c_void,
                &info,
                0,
                SRCCOPY,
            );
            ReleaseDC(self.hwnd, dc);
        }
    }
}
