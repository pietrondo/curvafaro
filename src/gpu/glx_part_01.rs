use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr};

use crate::dc::pvr2_ta::{GpuVertex, TaScene};
use crate::gpu::{compute_viewport, AspectMode, DlssStatus, GpuBackend, GpuInfo, OverlayLayer, PresentConfig};

const RTLD_LAZY: c_int = 1;
const GLX_RGBA_BIT: c_int = 1;
const GLX_WINDOW_BIT: c_int = 1;
const GLX_X_RENDERABLE: c_int = 0x8012;
const GLX_DRAWABLE_TYPE: c_int = 0x8010;
const GLX_RENDER_TYPE: c_int = 0x8011;
const GLX_RED_SIZE: c_int = 8;
const GLX_GREEN_SIZE: c_int = 9;
const GLX_BLUE_SIZE: c_int = 10;
const GLX_DEPTH_SIZE: c_int = 12;
const GLX_DOUBLEBUFFER: c_int = 5;
const GLX_RGBA_TYPE: c_int = 0x8009;
const GLX_CONTEXT_MAJOR_VERSION_ARB: c_int = 0x2091;
const GLX_CONTEXT_MINOR_VERSION_ARB: c_int = 0x2092;
const GLX_CONTEXT_PROFILE_MASK_ARB: c_int = 0x9126;
const GLX_CONTEXT_CORE_PROFILE_BIT_ARB: c_int = 0x00000001;

const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_TEXTURE0: u32 = 0x84C0;
const GL_TEXTURE1: u32 = 0x84C1;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
const GL_TEXTURE_WRAP_S: u32 = 0x2802;
const GL_TEXTURE_WRAP_T: u32 = 0x2803;
const GL_NEAREST: i32 = 0x2600;
const GL_LINEAR: i32 = 0x2601;
const GL_CLAMP_TO_EDGE: i32 = 0x812F;
const GL_RGBA: u32 = 0x1908;
const GL_BGRA: u32 = 0x80E1;
const GL_RGBA8: i32 = 0x8058;
const GL_DEPTH_COMPONENT: u32 = 0x1902;
const GL_DEPTH_COMPONENT24: i32 = 0x81A6;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_UNSIGNED_INT: u32 = 0x1405;
const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_READ_FRAMEBUFFER: u32 = 0x8CA8;
const GL_DRAW_FRAMEBUFFER: u32 = 0x8CA9;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_DEPTH_ATTACHMENT: u32 = 0x8D00;
const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
const GL_RENDERBUFFER: u32 = 0x8D41;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
const GL_DEPTH_BUFFER_BIT: u32 = 0x0100;
const GL_DEPTH_TEST: u32 = 0x0B71;
const GL_BLEND: u32 = 0x0BE2;
const GL_SCISSOR_TEST: u32 = 0x0C11;
const GL_CULL_FACE: u32 = 0x0B44;
const GL_FUNC_ADD: u32 = 0x8006;
const GL_ZERO: u32 = 0;
const GL_ONE: u32 = 1;
const GL_SRC_ALPHA: u32 = 0x0302;
const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
const GL_DST_ALPHA: u32 = 0x0304;
const GL_ONE_MINUS_DST_ALPHA: u32 = 0x0305;
const GL_DST_COLOR: u32 = 0x0306;
const GL_ONE_MINUS_DST_COLOR: u32 = 0x0307;
const GL_NEVER: u32 = 0x0200;
const GL_LESS: u32 = 0x0201;
const GL_EQUAL: u32 = 0x0202;
const GL_LEQUAL: u32 = 0x0203;
const GL_GREATER: u32 = 0x0204;
const GL_NOTEQUAL: u32 = 0x0205;
const GL_GEQUAL: u32 = 0x0206;
const GL_ALWAYS: u32 = 0x0207;
const GL_ARRAY_BUFFER: u32 = 0x8892;
const GL_DYNAMIC_DRAW: u32 = 0x88E8;
const GL_TRIANGLES: u32 = 0x0004;
const GL_VERTEX_SHADER: u32 = 0x8B31;
const GL_FRAGMENT_SHADER: u32 = 0x8B30;
const GL_COMPILE_STATUS: u32 = 0x8B81;
const GL_LINK_STATUS: u32 = 0x8B82;
const GL_MAX_SAMPLES: u32 = 0x8D57;
const GL_RENDERER: u32 = 0x1F01;

#[repr(C)]
struct XVisualInfo {
    visual: *mut c_void,
    visualid: c_ulong,
    screen: c_int,
    depth: c_int,
    class: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
    colormap_size: c_int,
    bits_per_rgb: c_int,
}

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}

type FnGetProc = unsafe extern "C" fn(*const u8) -> *mut c_void;

unsafe fn open_lib(names: &[&[u8]]) -> Option<*mut c_void> {
    for n in names {
        let p = dlopen(n.as_ptr() as *const c_char, RTLD_LAZY);
        if !p.is_null() {
            return Some(p);
        }
    }
    None
}

unsafe fn sym<T: Copy>(handle: *mut c_void, name: &[u8]) -> Option<T> {
    let p = dlsym(handle, name.as_ptr() as *const c_char);
    if p.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&p))
    }
}

struct X11 {
    lib: *mut c_void,
    open_display: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    close_display: unsafe extern "C" fn(*mut c_void) -> c_int,
    root_window: unsafe extern "C" fn(*mut c_void, c_int) -> c_ulong,
    create_simple_window: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        c_int,
        c_int,
        c_uint,
        c_uint,
        c_uint,
        c_ulong,
        c_ulong,
    ) -> c_ulong,
    map_window: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    destroy_window: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    default_screen: unsafe extern "C" fn(*mut c_void) -> c_int,
    default_visual: unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void,
    visual_id: unsafe extern "C" fn(*mut c_void) -> c_ulong,
    get_geometry: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        *mut c_ulong,
        *mut c_int,
        *mut c_int,
        *mut c_uint,
        *mut c_uint,
        *mut c_uint,
        *mut c_uint,
    ) -> c_int,
    free: unsafe extern "C" fn(*mut c_void) -> c_int,
}

impl X11 {
    unsafe fn load() -> Option<Self> {
        let lib = open_lib(&[b"libX11.so.6\0", b"libX11.so\0"])?;
        let loaded = (|| {
            Some(Self {
                lib,
                open_display: sym(lib, b"XOpenDisplay\0")?,
                close_display: sym(lib, b"XCloseDisplay\0")?,
                root_window: sym(lib, b"XRootWindow\0")?,
                create_simple_window: sym(lib, b"XCreateSimpleWindow\0")?,
                map_window: sym(lib, b"XMapWindow\0")?,
                destroy_window: sym(lib, b"XDestroyWindow\0")?,
                default_screen: sym(lib, b"XDefaultScreen\0")?,
                default_visual: sym(lib, b"XDefaultVisual\0")?,
                visual_id: sym(lib, b"XVisualIDFromVisual\0")?,
                get_geometry: sym(lib, b"XGetGeometry\0")?,
                free: sym(lib, b"XFree\0")?,
            })
        })();
        if loaded.is_none() {
            dlclose(lib);
        }
        loaded
    }
}

// libX11 and libGL stay loaded for the process lifetime: Mesa registers display
// hooks, and unloading libGL before the X11 display closes crashes on exit.
impl Drop for X11 {
    fn drop(&mut self) {}
}

struct Glx {
    lib: *mut c_void,
    choose_fb_config: unsafe extern "C" fn(*mut c_void, c_int, *const c_int, *mut c_int) -> *mut *mut c_void,
    get_visual_from_fb_config: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut XVisualInfo,
    create_new_context: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_void, c_int) -> *mut c_void,
    make_current: unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_void) -> c_int,
    swap_buffers: unsafe extern "C" fn(*mut c_void, c_ulong),
    destroy_context: unsafe extern "C" fn(*mut c_void, *mut c_void),
    get_proc: FnGetProc,
}

impl Glx {
    unsafe fn load() -> Option<Self> {
        let lib = open_lib(&[b"libGL.so.1\0", b"libGL.so\0"])?;
        let get_proc = dlsym(lib, b"glXGetProcAddressARB\0".as_ptr() as *const c_char);
        let get_proc = if get_proc.is_null() {
            dlsym(lib, b"glXGetProcAddress\0".as_ptr() as *const c_char)
        } else {
            get_proc
        };
        let loaded = (|| {
            if get_proc.is_null() {
                return None;
            }
            Some(Self {
                lib,
                choose_fb_config: sym(lib, b"glXChooseFBConfig\0")?,
                get_visual_from_fb_config: sym(lib, b"glXGetVisualFromFBConfig\0")?,
                create_new_context: sym(lib, b"glXCreateNewContext\0")?,
                make_current: sym(lib, b"glXMakeCurrent\0")?,
                swap_buffers: sym(lib, b"glXSwapBuffers\0")?,
                destroy_context: sym(lib, b"glXDestroyContext\0")?,
                get_proc: std::mem::transmute(get_proc),
            })
        })();
        if loaded.is_none() {
            dlclose(lib);
        }
        loaded
    }
}

impl Drop for Glx {
    fn drop(&mut self) {}
}

macro_rules! gl_api {
    ($( $field:ident : $name:literal => fn($($arg:ty),*) -> $ret:ty );* $(;)?) => {
        struct Gl { $( $field: unsafe extern "C" fn($($arg),*) -> $ret, )* }
        impl Gl {
            unsafe fn load(get: FnGetProc, lib: *mut c_void) -> Option<Self> {
                Some(Self { $(
                    $field: {
                        let mut p = get(concat!($name, "\0").as_ptr());
                        if p.is_null() {
                            p = dlsym(lib, concat!($name, "\0").as_ptr() as *const c_char);
                        }
                        if p.is_null() { return None; }
                        std::mem::transmute(p)
                    },
                )* })
            }
        }
    };
}

gl_api! {
    glClear: "glClear" => fn(u32) -> ();
    glClearColor: "glClearColor" => fn(f32, f32, f32, f32) -> ();
    glClearDepth: "glClearDepth" => fn(f64) -> ();
    glViewport: "glViewport" => fn(c_int, c_int, c_int, c_int) -> ();
    glScissor: "glScissor" => fn(c_int, c_int, c_int, c_int) -> ();
    glEnable: "glEnable" => fn(u32) -> ();
    glDisable: "glDisable" => fn(u32) -> ();
    glBlendFunc: "glBlendFunc" => fn(u32, u32) -> ();
    glBlendEquation: "glBlendEquation" => fn(u32) -> ();
    glDepthFunc: "glDepthFunc" => fn(u32) -> ();
    glDepthMask: "glDepthMask" => fn(u8) -> ();
    glColorMask: "glColorMask" => fn(u8, u8, u8, u8) -> ();
    glDrawArrays: "glDrawArrays" => fn(u32, c_int, c_int) -> ();
    glPixelStorei: "glPixelStorei" => fn(u32, c_int) -> ();
    glReadPixels: "glReadPixels" => fn(c_int, c_int, c_int, c_int, u32, u32, *mut c_void) -> ();
    glGetError: "glGetError" => fn() -> u32;
    glGetString: "glGetString" => fn(u32) -> *const u8;
    glGetIntegerv: "glGetIntegerv" => fn(u32, *mut c_int) -> ();
    glGenTextures: "glGenTextures" => fn(c_int, *mut u32) -> ();
    glDeleteTextures: "glDeleteTextures" => fn(c_int, *const u32) -> ();
    glBindTexture: "glBindTexture" => fn(u32, u32) -> ();
    glTexImage2D: "glTexImage2D" => fn(u32, c_int, c_int, c_int, c_int, c_int, u32, u32, *const c_void) -> ();
    glTexSubImage2D: "glTexSubImage2D" => fn(u32, c_int, c_int, c_int, c_int, c_int, u32, u32, *const c_void) -> ();
    glTexParameteri: "glTexParameteri" => fn(u32, u32, c_int) -> ();
    glActiveTexture: "glActiveTexture" => fn(u32) -> ();
    glGenFramebuffers: "glGenFramebuffers" => fn(c_int, *mut u32) -> ();
    glDeleteFramebuffers: "glDeleteFramebuffers" => fn(c_int, *const u32) -> ();
    glBindFramebuffer: "glBindFramebuffer" => fn(u32, u32) -> ();
    glFramebufferTexture2D: "glFramebufferTexture2D" => fn(u32, u32, u32, u32, c_int) -> ();
    glFramebufferRenderbuffer: "glFramebufferRenderbuffer" => fn(u32, u32, u32, u32) -> ();
    glCheckFramebufferStatus: "glCheckFramebufferStatus" => fn(u32) -> u32;
    glGenRenderbuffers: "glGenRenderbuffers" => fn(c_int, *mut u32) -> ();
    glDeleteRenderbuffers: "glDeleteRenderbuffers" => fn(c_int, *const u32) -> ();
    glBindRenderbuffer: "glBindRenderbuffer" => fn(u32, u32) -> ();
    glRenderbufferStorageMultisample: "glRenderbufferStorageMultisample" => fn(u32, c_int, u32, c_int, c_int) -> ();
    glBlitFramebuffer: "glBlitFramebuffer" => fn(c_int, c_int, c_int, c_int, c_int, c_int, c_int, c_int, u32, u32) -> ();
    glCreateShader: "glCreateShader" => fn(u32) -> u32;
    glShaderSource: "glShaderSource" => fn(u32, c_int, *const *const c_char, *const c_int) -> ();
    glCompileShader: "glCompileShader" => fn(u32) -> ();
    glGetShaderiv: "glGetShaderiv" => fn(u32, u32, *mut c_int) -> ();
    glGetShaderInfoLog: "glGetShaderInfoLog" => fn(u32, c_int, *mut c_int, *mut c_char) -> ();
    glDeleteShader: "glDeleteShader" => fn(u32) -> ();
    glCreateProgram: "glCreateProgram" => fn() -> u32;
    glAttachShader: "glAttachShader" => fn(u32, u32) -> ();
    glLinkProgram: "glLinkProgram" => fn(u32) -> ();
    glGetProgramiv: "glGetProgramiv" => fn(u32, u32, *mut c_int) -> ();
    glGetProgramInfoLog: "glGetProgramInfoLog" => fn(u32, c_int, *mut c_int, *mut c_char) -> ();
    glUseProgram: "glUseProgram" => fn(u32) -> ();
    glDeleteProgram: "glDeleteProgram" => fn(u32) -> ();
    glGetUniformLocation: "glGetUniformLocation" => fn(u32, *const c_char) -> c_int;
    glUniform1i: "glUniform1i" => fn(c_int, c_int) -> ();
    glUniform1f: "glUniform1f" => fn(c_int, f32) -> ();
    glUniform1ui: "glUniform1ui" => fn(c_int, u32) -> ();
    glGenVertexArrays: "glGenVertexArrays" => fn(c_int, *mut u32) -> ();
    glBindVertexArray: "glBindVertexArray" => fn(u32) -> ();
    glDeleteVertexArrays: "glDeleteVertexArrays" => fn(c_int, *const u32) -> ();
    glGenBuffers: "glGenBuffers" => fn(c_int, *mut u32) -> ();
    glBindBuffer: "glBindBuffer" => fn(u32, u32) -> ();
    glBufferData: "glBufferData" => fn(u32, isize, *const c_void, u32) -> ();
    glDeleteBuffers: "glDeleteBuffers" => fn(c_int, *const u32) -> ();
    glEnableVertexAttribArray: "glEnableVertexAttribArray" => fn(u32) -> ();
    glVertexAttribPointer: "glVertexAttribPointer" => fn(u32, c_int, u32, u8, c_int, *const c_void) -> ();
    glGenSamplers: "glGenSamplers" => fn(c_int, *mut u32) -> ();
    glDeleteSamplers: "glDeleteSamplers" => fn(c_int, *const u32) -> ();
    glBindSampler: "glBindSampler" => fn(u32, u32) -> ();
    glSamplerParameteri: "glSamplerParameteri" => fn(u32, u32, c_int) -> ();
}
