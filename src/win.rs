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
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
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
            Some(Window { hwnd, width, height })
        }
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
