//! Native X11 window for Linux/Unix via runtime `dlopen("libX11.so.6")`
//! (zero Rust crate dependencies and zero `libx11-dev` link-time requirement).
//!
//! When `DISPLAY` is unset, `libX11.so.6` is unavailable, or `background` is
//! true (`--screenshot`, `--self-test`, CI), `Window::open` returns `None` and
//! all CLI/headless workflows continue unchanged.

#[cfg(unix)]
mod imp {
    use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CString};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};

    const RTLD_LAZY: c_int = 1;
    const KEY_PRESS: c_int = 2;
    const KEY_RELEASE: c_int = 3;
    const CLIENT_MESSAGE: c_int = 33;
    const KEY_PRESS_MASK: c_long = 1 << 0;
    const KEY_RELEASE_MASK: c_long = 1 << 1;
    const STRUCTURE_NOTIFY_MASK: c_long = 1 << 17;
    const EXPOSURE_MASK: c_long = 1 << 15;
    const Z_PIXMAP: c_int = 2;

    /// Matches the Win32 VK codes polled by `main.rs` and `settings.rs`.
    static KEY_STATE: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

    extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    type FnXOpenDisplay = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    type FnXCloseDisplay = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnXDefaultScreen = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnXRootWindow = unsafe extern "C" fn(*mut c_void, c_int) -> c_ulong;
    type FnXDefaultVisual = unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void;
    type FnXDefaultDepth = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
    type FnXDefaultGC = unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void;
    type FnXCreateSimpleWindow = unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        c_int,
        c_int,
        c_uint,
        c_uint,
        c_uint,
        c_ulong,
        c_ulong,
    ) -> c_ulong;
    type FnXDestroyWindow = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
    type FnXSelectInput = unsafe extern "C" fn(*mut c_void, c_ulong, c_long) -> c_int;
    type FnXStoreName = unsafe extern "C" fn(*mut c_void, c_ulong, *const c_char) -> c_int;
    type FnXMapWindow = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
    type FnXFlush = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnXPending = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnXNextEvent = unsafe extern "C" fn(*mut c_void, *mut XEvent) -> c_int;
    type FnXInternAtom = unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong;
    type FnXSetWMProtocols = unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_ulong, c_int) -> c_int;
    type FnXLookupKeysym = unsafe extern "C" fn(*mut XKeyEvent, c_int) -> c_ulong;
    type FnXGetGeometry = unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        *mut c_ulong,
        *mut c_int,
        *mut c_int,
        *mut c_uint,
        *mut c_uint,
        *mut c_uint,
        *mut c_uint,
    ) -> c_int;
    type FnXCreateImage = unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        c_uint,
        c_int,
        c_int,
        *mut c_char,
        c_uint,
        c_uint,
        c_int,
        c_int,
    ) -> *mut XImage;
    type FnXPutImage = unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        *mut c_void,
        *mut XImage,
        c_int,
        c_int,
        c_int,
        c_int,
        c_uint,
        c_uint,
    ) -> c_int;
    type FnXSendEvent = unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_long, *mut XEvent) -> c_int;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XKeyEvent {
        event_type: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: *mut c_void,
        window: c_ulong,
        root: c_ulong,
        subwindow: c_ulong,
        time: c_ulong,
        x: c_int,
        y: c_int,
        x_root: c_int,
        y_root: c_int,
        state: c_uint,
        keycode: c_uint,
        same_screen: c_int,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XClientMessageEvent {
        event_type: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: *mut c_void,
        window: c_ulong,
        message_type: c_ulong,
        format: c_int,
        data: [c_long; 5],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    union XEvent {
        event_type: c_int,
        key: XKeyEvent,
        client_message: XClientMessageEvent,
        pad: [c_long; 24],
    }

    #[repr(C)]
    struct XImageFuncs {
        create_image: *const c_void,
        destroy_image: Option<unsafe extern "C" fn(*mut XImage) -> c_int>,
        get_pixel: *const c_void,
        put_pixel: *const c_void,
        sub_image: *const c_void,
        add_pixel: *const c_void,
    }

    #[repr(C)]
    struct XImage {
        width: c_int,
        height: c_int,
        xoffset: c_int,
        format: c_int,
        data: *mut c_char,
        byte_order: c_int,
        bitmap_unit: c_int,
        bitmap_bit_order: c_int,
        bitmap_pad: c_int,
        depth: c_int,
        bytes_per_line: c_int,
        bits_per_pixel: c_int,
        red_mask: c_ulong,
        green_mask: c_ulong,
        blue_mask: c_ulong,
        obdata: *mut c_char,
        f: XImageFuncs,
    }

    struct X11 {
        lib: *mut c_void,
        open_display: FnXOpenDisplay,
        close_display: FnXCloseDisplay,
        default_screen: FnXDefaultScreen,
        root_window: FnXRootWindow,
        default_visual: FnXDefaultVisual,
        default_depth: FnXDefaultDepth,
        default_gc: FnXDefaultGC,
        create_simple_window: FnXCreateSimpleWindow,
        destroy_window: FnXDestroyWindow,
        select_input: FnXSelectInput,
        store_name: FnXStoreName,
        map_window: FnXMapWindow,
        flush: FnXFlush,
        pending: FnXPending,
        next_event: FnXNextEvent,
        intern_atom: FnXInternAtom,
        set_wm_protocols: FnXSetWMProtocols,
        lookup_keysym: FnXLookupKeysym,
        get_geometry: FnXGetGeometry,
        create_image: FnXCreateImage,
        put_image: FnXPutImage,
        send_event: FnXSendEvent,
    }

    // SAFETY: function pointers are loaded once from libX11.so.6 and used only
    // from the window owner.
    unsafe impl Send for X11 {}

    impl X11 {
        unsafe fn load() -> Option<X11> {
            let names = [b"libX11.so.6\0".as_slice(), b"libX11.so\0".as_slice()];
            let mut lib = std::ptr::null_mut();
            for n in names {
                lib = dlopen(n.as_ptr() as *const c_char, RTLD_LAZY);
                if !lib.is_null() {
                    break;
                }
            }
            if lib.is_null() {
                return None;
            }
            macro_rules! sym {
                ($name:literal, $ty:ty) => {{
                    let p = dlsym(lib, concat!($name, "\0").as_ptr() as *const c_char);
                    if p.is_null() {
                        dlclose(lib);
                        return None;
                    }
                    std::mem::transmute::<*mut c_void, $ty>(p)
                }};
            }
            Some(X11 {
                lib,
                open_display: sym!("XOpenDisplay", FnXOpenDisplay),
                close_display: sym!("XCloseDisplay", FnXCloseDisplay),
                default_screen: sym!("XDefaultScreen", FnXDefaultScreen),
                root_window: sym!("XRootWindow", FnXRootWindow),
                default_visual: sym!("XDefaultVisual", FnXDefaultVisual),
                default_depth: sym!("XDefaultDepth", FnXDefaultDepth),
                default_gc: sym!("XDefaultGC", FnXDefaultGC),
                create_simple_window: sym!("XCreateSimpleWindow", FnXCreateSimpleWindow),
                destroy_window: sym!("XDestroyWindow", FnXDestroyWindow),
                select_input: sym!("XSelectInput", FnXSelectInput),
                store_name: sym!("XStoreName", FnXStoreName),
                map_window: sym!("XMapWindow", FnXMapWindow),
                flush: sym!("XFlush", FnXFlush),
                pending: sym!("XPending", FnXPending),
                next_event: sym!("XNextEvent", FnXNextEvent),
                intern_atom: sym!("XInternAtom", FnXInternAtom),
                set_wm_protocols: sym!("XSetWMProtocols", FnXSetWMProtocols),
                lookup_keysym: sym!("XLookupKeysym", FnXLookupKeysym),
                get_geometry: sym!("XGetGeometry", FnXGetGeometry),
                create_image: sym!("XCreateImage", FnXCreateImage),
                put_image: sym!("XPutImage", FnXPutImage),
                send_event: sym!("XSendEvent", FnXSendEvent),
            })
        }
    }

    impl Drop for X11 {
        fn drop(&mut self) {
            // SAFETY: lib was opened with dlopen and is closed once on drop.
            unsafe { dlclose(self.lib) };
        }
    }

    /// Maps an X11 keysym to the Win32 VK code used by `main.rs` and `settings.rs`.
    fn keysym_to_vk(ks: c_ulong) -> Option<usize> {
        Some(match ks {
            0xFF51 => 0x25, // Left
            0xFF52 => 0x26, // Up
            0xFF53 => 0x27, // Right
            0xFF54 => 0x28, // Down
            0xFF0D => 0x0D, // Return -> Enter
            0xFF1B => 0x1B, // Escape
            0xFF08 => 0x08, // BackSpace
            0xFFC6 => 0x78, // F9
            0x0020 => 0x20, // Space
            0xFFE1 => 0xA0, // Shift_L
            0xFFE2 => 0xA1, // Shift_R
            0x41 | 0x61 => 0x41, // A
            0x51 | 0x71 => 0x51, // Q
            0x53 | 0x73 => 0x53, // S
            0x57 | 0x77 => 0x57, // W
            0x58 | 0x78 => 0x58, // X
            0x5A | 0x7A => 0x5A, // Z
            _ => return None,
        })
    }

    pub fn key_down(vk: i32) -> bool {
        if vk >= 0 && (vk as usize) < KEY_STATE.len() {
            KEY_STATE[vk as usize].load(Ordering::Relaxed)
        } else {
            false
        }
    }

    pub fn poll_pad_from_keyboard(pad: &mut crate::dc::mem::Pad) {
        let mut buttons = 0u16;
        if key_down(0x0D) { buttons |= 0x0008; } // Enter = START
        if key_down(0x5A) || key_down(0x20) { buttons |= 0x0004; } // Z / Space = A
        if key_down(0x58) || key_down(0x08) { buttons |= 0x0002; } // X / BackSpace = B
        if key_down(0x41) { buttons |= 0x0400; } // A = X
        if key_down(0x53) { buttons |= 0x0200; } // S = Y
        if key_down(0x26) { buttons |= 0x0010; } // Up
        if key_down(0x28) { buttons |= 0x0020; } // Down
        if key_down(0x25) { buttons |= 0x0040; } // Left
        if key_down(0x27) { buttons |= 0x0080; } // Right
        pad.buttons = buttons;
        pad.joy_x = if key_down(0x25) {
            0x00
        } else if key_down(0x27) {
            0xFF
        } else {
            0x80
        };
        pad.right_trigger = if key_down(0x57) || key_down(0xA1) { 0xFF } else { 0 };
        pad.left_trigger = if key_down(0x51) || key_down(0xA0) { 0xFF } else { 0 };
    }

    pub fn poll_pad_from_input(pad: &mut crate::dc::mem::Pad, _gamepad_enabled: bool, _deadzone_pct: u8) {
        poll_pad_from_keyboard(pad);
    }

    struct ScaleBuf {
        pixels: Vec<u32>,
    }

    fn scale_buffer() -> &'static Mutex<ScaleBuf> {
        static BUF: OnceLock<Mutex<ScaleBuf>> = OnceLock::new();
        BUF.get_or_init(|| Mutex::new(ScaleBuf { pixels: Vec::new() }))
    }

    pub struct Window {
        x11: X11,
        display: *mut c_void,
        window: c_ulong,
        visual: *mut c_void,
        gc: *mut c_void,
        depth: c_int,
        wm_delete: c_ulong,
        wm_state: c_ulong,
        wm_fullscreen: c_ulong,
        fullscreen: bool,
    }

    impl Window {
        pub fn open(title: &str, width: i32, height: i32, background: bool) -> Option<Window> {
            if background || std::env::var_os("DISPLAY").is_none() {
                return None;
            }
            // SAFETY: libX11 loaded dynamically; all returned handles checked for null.
            unsafe {
                let x11 = X11::load()?;
                let display = (x11.open_display)(std::ptr::null());
                if display.is_null() {
                    return None;
                }
                let screen = (x11.default_screen)(display);
                let root = (x11.root_window)(display, screen);
                let visual = (x11.default_visual)(display, screen);
                let depth = (x11.default_depth)(display, screen);
                let gc = (x11.default_gc)(display, screen);
                let window = (x11.create_simple_window)(
                    display,
                    root,
                    0,
                    0,
                    width.max(1) as c_uint,
                    height.max(1) as c_uint,
                    0,
                    0,
                    0,
                );
                if window == 0 {
                    (x11.close_display)(display);
                    return None;
                }
                (x11.select_input)(
                    display,
                    window,
                    KEY_PRESS_MASK | KEY_RELEASE_MASK | STRUCTURE_NOTIFY_MASK | EXPOSURE_MASK,
                );
                let mut wm_delete = (x11.intern_atom)(display, b"WM_DELETE_WINDOW\0".as_ptr() as *const c_char, 0);
                (x11.set_wm_protocols)(display, window, &mut wm_delete, 1);
                let wm_state = (x11.intern_atom)(display, b"_NET_WM_STATE\0".as_ptr() as *const c_char, 0);
                let wm_fullscreen = (x11.intern_atom)(display, b"_NET_WM_STATE_FULLSCREEN\0".as_ptr() as *const c_char, 0);
                if let Ok(c) = CString::new(title) {
                    (x11.store_name)(display, window, c.as_ptr());
                }
                (x11.map_window)(display, window);
                (x11.flush)(display);
                Some(Window {
                    x11,
                    display,
                    window,
                    visual,
                    gc,
                    depth,
                    wm_delete,
                    wm_state,
                    wm_fullscreen,
                    fullscreen: false,
                })
            }
        }

        pub fn raw_hwnd(&self) -> *mut c_void {
            std::ptr::null_mut()
        }

        pub fn set_title(&self, text: &str) {
            if let Ok(c) = CString::new(text) {
                // SAFETY: display and window are valid until Drop.
                unsafe {
                    (self.x11.store_name)(self.display, self.window, c.as_ptr());
                }
            }
        }

        pub fn set_fullscreen(&mut self, fullscreen: bool) {
            if self.fullscreen == fullscreen || self.wm_state == 0 || self.wm_fullscreen == 0 {
                return;
            }
            self.fullscreen = fullscreen;
            // SAFETY: send standard EWMH _NET_WM_STATE_FULLSCREEN client message to root.
            unsafe {
                let screen = (self.x11.default_screen)(self.display);
                let root = (self.x11.root_window)(self.display, screen);
                let mut ev = XEvent { pad: [0; 24] };
                ev.client_message = XClientMessageEvent {
                    event_type: CLIENT_MESSAGE,
                    serial: 0,
                    send_event: 1,
                    display: self.display,
                    window: self.window,
                    message_type: self.wm_state,
                    format: 32,
                    data: [
                        if fullscreen { 1 } else { 0 },
                        self.wm_fullscreen as c_long,
                        0,
                        1,
                        0,
                    ],
                };
                (self.x11.send_event)(self.display, root, 0, (1 << 20) | (1 << 19), &mut ev);
                (self.x11.flush)(self.display);
            }
        }

        pub fn pump(&self) -> bool {
            let mut closed = false;
            // SAFETY: display is valid until Drop.
            unsafe {
                while (self.x11.pending)(self.display) > 0 {
                    let mut ev = XEvent { pad: [0; 24] };
                    (self.x11.next_event)(self.display, &mut ev);
                    match ev.event_type {
                        KEY_PRESS | KEY_RELEASE => {
                            let pressed = ev.event_type == KEY_PRESS;
                            let ks = (self.x11.lookup_keysym)(&mut ev.key, 0);
                            if let Some(vk) = keysym_to_vk(ks) {
                                KEY_STATE[vk].store(pressed, Ordering::Relaxed);
                            }
                        }
                        CLIENT_MESSAGE => {
                            if ev.client_message.data[0] as c_ulong == self.wm_delete {
                                closed = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            closed
        }

        pub fn present(&self, pixels: &[u32], src_w: i32, src_h: i32) {
            if src_w <= 0 || src_h <= 0 || pixels.len() < (src_w as usize) * (src_h as usize) {
                return;
            }
            // SAFETY: query current window size and blit an XImage in ZPixmap format.
            unsafe {
                let mut root = 0;
                let (mut x, mut y) = (0, 0);
                let (mut dst_w, mut dst_h, mut border, mut depth) = (0, 0, 0, 0);
                if (self.x11.get_geometry)(
                    self.display,
                    self.window,
                    &mut root,
                    &mut x,
                    &mut y,
                    &mut dst_w,
                    &mut dst_h,
                    &mut border,
                    &mut depth,
                ) == 0
                    || dst_w == 0
                    || dst_h == 0
                {
                    return;
                }
                let mut guard = scale_buffer().lock().unwrap_or_else(|e| e.into_inner());
                let (dw, dh) = (dst_w as usize, dst_h as usize);
                let (sw, sh) = (src_w as usize, src_h as usize);
                guard.pixels.resize(dw * dh, 0);
                if dw == sw && dh == sh {
                    guard.pixels.copy_from_slice(&pixels[..sw * sh]);
                } else {
                    let x_step = ((sw as u64) << 16) / dw as u64;
                    let y_step = ((sh as u64) << 16) / dh as u64;
                    let mut y_acc = 0u64;
                    let mut prev_sy = usize::MAX;
                    for yy in 0..dh {
                        let sy = ((y_acc >> 16) as usize).min(sh - 1);
                        y_acc += y_step;
                        let dst_row = yy * dw;
                        if sy == prev_sy && yy > 0 {
                            let prev_row = (yy - 1) * dw;
                            guard.pixels.copy_within(prev_row..prev_row + dw, dst_row);
                        } else {
                            let src_row = &pixels[sy * sw..(sy + 1) * sw];
                            let dst = &mut guard.pixels[dst_row..dst_row + dw];
                            let mut x_acc = 0u64;
                            for p in dst.iter_mut() {
                                let sx = ((x_acc >> 16) as usize).min(sw - 1);
                                *p = src_row[sx];
                                x_acc += x_step;
                            }
                            prev_sy = sy;
                        }
                    }
                }
                let img = (self.x11.create_image)(
                    self.display,
                    self.visual,
                    self.depth as c_uint,
                    Z_PIXMAP,
                    0,
                    guard.pixels.as_ptr() as *mut c_char,
                    dst_w,
                    dst_h,
                    32,
                    0,
                );
                if !img.is_null() {
                    (self.x11.put_image)(
                        self.display,
                        self.window,
                        self.gc,
                        img,
                        0,
                        0,
                        0,
                        0,
                        dst_w,
                        dst_h,
                    );
                    (self.x11.flush)(self.display);
                    // Prevent XDestroyImage from freeing Rust's Vec backing buffer.
                    (*img).data = std::ptr::null_mut();
                    if let Some(destroy) = (*img).f.destroy_image {
                        destroy(img);
                    }
                }
            }
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            // SAFETY: handles are valid and released once on drop.
            unsafe {
                (self.x11.destroy_window)(self.display, self.window);
                (self.x11.close_display)(self.display);
            }
        }
    }
}

#[cfg(not(unix))]
mod imp {
    pub struct Window;
    pub fn key_down(_key: i32) -> bool { false }
    pub fn poll_pad_from_keyboard(_pad: &mut crate::dc::mem::Pad) {}
    pub fn poll_pad_from_input(_pad: &mut crate::dc::mem::Pad, _gamepad_enabled: bool, _deadzone_pct: u8) {}
    impl Window {
        pub fn open(_title: &str, _width: i32, _height: i32, _background: bool) -> Option<Window> { None }
        pub fn raw_hwnd(&self) -> *mut std::ffi::c_void { std::ptr::null_mut() }
        pub fn set_title(&self, _text: &str) {}
        pub fn set_fullscreen(&mut self, _fullscreen: bool) {}
        pub fn pump(&self) -> bool { false }
        pub fn present(&self, _pixels: &[u32], _src_w: i32, _src_h: i32) {}
    }
}

pub use imp::{key_down, poll_pad_from_input, poll_pad_from_keyboard, Window};
