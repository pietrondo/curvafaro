#[derive(Clone, Copy)]
struct PvrUniforms {
    screen_w: i32,
    screen_h: i32,
    alpha_ref: i32,
    flags: i32,
    tex0: i32,
}

#[derive(Clone, Copy)]
struct UpUniforms {
    src_tex: i32,
    depth_tex: i32,
    tex_w: i32,
    tex_h: i32,
    inv_w: i32,
    inv_h: i32,
    mode: i32,
    sharpness: i32,
    flags: i32,
    uv_scale_y: i32,
}

struct GlTex {
    tex: u32,
    width: u32,
    height: u32,
    is_yuv: bool,
    content_gen: u64,
    content_hash: u64,
    last_used: u64,
}

pub struct GpuRenderer {
    info: GpuInfo,
    x11: X11,
    glx: Glx,
    gl: Gl,
    display: *mut c_void,
    xid: c_ulong,
    fallback_w: u32,
    fallback_h: u32,
    context: *mut c_void,
    prog_pvr2: u32,
    prog_up: u32,
    prog_overlay: u32,
    u_pvr: PvrUniforms,
    u_up: UpUniforms,
    u_ov_tex0: i32,
    vao_scene: u32,
    vao_fs: u32,
    vbo: u32,
    vbo_verts: usize,
    samp_linear: u32,
    samp_point: u32,
    scene_fbo: u32,
    scene_tex: u32,
    depth_tex: u32,
    msaa_fbo: u32,
    msaa_color: u32,
    msaa_depth: u32,
    msaa_samples: u32,
    internal_w: u32,
    internal_h: u32,
    fb_tex: u32,
    fb_w: u32,
    fb_h: u32,
    ov_tex: u32,
    ov_w: u32,
    ov_h: u32,
    ov_hash: u64,
    dummy_tex: u32,
    tex_cache: HashMap<u64, GlTex>,
    frame_counter: u64,
    last_scene_id: u64,
    last_msaa: u32,
}

fn hash_rgba(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        let w = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        h ^= w;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    for &b in chunks.remainder() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

unsafe fn compile_gl_shader(gl: &Gl, ty: u32, src: &str) -> Result<u32, String> {
    let sh = (gl.glCreateShader)(ty);
    if sh == 0 {
        return Err("glCreateShader failed".to_owned());
    }
    let ptr = src.as_ptr() as *const c_char;
    let len = src.len() as c_int;
    (gl.glShaderSource)(sh, 1, &ptr, &len);
    (gl.glCompileShader)(sh);
    let mut ok = 0;
    (gl.glGetShaderiv)(sh, GL_COMPILE_STATUS, &mut ok);
    if ok == 0 {
        let mut n = 0;
        (gl.glGetShaderiv)(sh, 0x8B84, &mut n);
        let mut buf = vec![0u8; n.max(1) as usize];
        (gl.glGetShaderInfoLog)(sh, buf.len() as c_int, &mut n, buf.as_mut_ptr() as *mut c_char);
        (gl.glDeleteShader)(sh);
        let log = String::from_utf8_lossy(&buf[..n.max(0) as usize]).into_owned();
        return Err(format!("GLSL shader compile failed: {log}"));
    }
    Ok(sh)
}

unsafe fn link_gl_program(gl: &Gl, vs_src: &str, fs_src: &str) -> Result<u32, String> {
    let vs = compile_gl_shader(gl, GL_VERTEX_SHADER, vs_src)?;
    let fs = match compile_gl_shader(gl, GL_FRAGMENT_SHADER, fs_src) {
        Ok(fs) => fs,
        Err(e) => {
            (gl.glDeleteShader)(vs);
            return Err(e);
        }
    };
    let prog = (gl.glCreateProgram)();
    if prog == 0 {
        (gl.glDeleteShader)(vs);
        (gl.glDeleteShader)(fs);
        return Err("glCreateProgram failed".to_owned());
    }
    (gl.glAttachShader)(prog, vs);
    (gl.glAttachShader)(prog, fs);
    (gl.glLinkProgram)(prog);
    (gl.glDeleteShader)(vs);
    (gl.glDeleteShader)(fs);
    let mut ok = 0;
    (gl.glGetProgramiv)(prog, GL_LINK_STATUS, &mut ok);
    if ok == 0 {
        let mut n = 0;
        (gl.glGetProgramiv)(prog, 0x8B84, &mut n);
        let mut buf = vec![0u8; n.max(1) as usize];
        (gl.glGetProgramInfoLog)(prog, buf.len() as c_int, &mut n, buf.as_mut_ptr() as *mut c_char);
        (gl.glDeleteProgram)(prog);
        let log = String::from_utf8_lossy(&buf[..n.max(0) as usize]).into_owned();
        return Err(format!("GLSL program link failed: {log}"));
    }
    Ok(prog)
}

unsafe fn uniform_loc(gl: &Gl, prog: u32, name: &[u8]) -> i32 {
    (gl.glGetUniformLocation)(prog, name.as_ptr() as *const c_char)
}

unsafe fn create_gl_texture(
    gl: &Gl,
    w: u32,
    h: u32,
    internal: i32,
    format: u32,
    ty: u32,
    filter: i32,
    data: *const c_void,
) -> u32 {
    let mut tex = 0u32;
    (gl.glGenTextures)(1, &mut tex);
    (gl.glBindTexture)(GL_TEXTURE_2D, tex);
    (gl.glTexImage2D)(
        GL_TEXTURE_2D,
        0,
        internal,
        w as c_int,
        h as c_int,
        0,
        format,
        ty,
        data,
    );
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, filter);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, filter);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    tex
}

unsafe fn check_fbo(gl: &Gl, label: &str) -> Result<(), String> {
    let status = (gl.glCheckFramebufferStatus)(GL_FRAMEBUFFER);
    if status != GL_FRAMEBUFFER_COMPLETE {
        return Err(format!("{label} incomplete: 0x{status:x}"));
    }
    Ok(())
}

impl GpuRenderer {
    pub fn probe_info() -> GpuInfo {
        GpuInfo {
            backend: "CPU SOFTWARE",
            adapter_name: "OpenGL/GLX unavailable".to_owned(),
            vram_mb: 0,
            is_nvidia: false,
            dlss: DlssStatus::UnavailableNonNvidia,
        }
    }

    pub fn for_hwnd(_hwnd: *mut c_void, _w: u32, _h: u32) -> Result<Self, String> {
        Err("Linux GPU backend requires an X11 window (GLX).".to_owned())
    }

    pub fn for_x11(display: *mut c_void, xid: u64, width: u32, height: u32) -> Result<Self, String> {
        if display.is_null() || xid == 0 {
            return Err("invalid X11 window for GLX".to_owned());
        }
        unsafe {
            let x11 = X11::load().ok_or_else(|| "libX11.so.6 not available".to_owned())?;
            let glx = Glx::load().ok_or_else(|| "libGL.so.1 not available".to_owned())?;
            let screen = (x11.default_screen)(display);
            let def_vis = (x11.default_visual)(display, screen);
            let def_vid = (x11.visual_id)(def_vis);
            let attrs = [
                GLX_X_RENDERABLE, 1, GLX_DRAWABLE_TYPE, GLX_WINDOW_BIT, GLX_RENDER_TYPE, GLX_RGBA_BIT,
                GLX_RED_SIZE, 8, GLX_GREEN_SIZE, 8, GLX_BLUE_SIZE, 8, GLX_DEPTH_SIZE, 24,
                GLX_DOUBLEBUFFER, 1, 0,
            ];
            let mut n = 0;
            let cfgs = (glx.choose_fb_config)(display, screen, attrs.as_ptr(), &mut n);
            if cfgs.is_null() || n <= 0 {
                return Err("no GLX framebuffer configurations".to_owned());
            }
            let mut chosen: *mut c_void = std::ptr::null_mut();
            for i in 0..n {
                let cfg = *cfgs.add(i as usize);
                let vi = (glx.get_visual_from_fb_config)(display, cfg);
                if !vi.is_null() {
                    if chosen.is_null() && (*vi).visualid == def_vid {
                        chosen = cfg;
                    }
                    (x11.free)(vi as *mut c_void);
                }
            }
            (x11.free)(cfgs as *mut c_void);
            if chosen.is_null() {
                return Err("no GLX FBConfig matches the X11 window visual".to_owned());
            }
            let mut ctx: *mut c_void = std::ptr::null_mut();
            let attribs = [
                GLX_CONTEXT_MAJOR_VERSION_ARB, 3, GLX_CONTEXT_MINOR_VERSION_ARB, 3,
                GLX_CONTEXT_PROFILE_MASK_ARB, GLX_CONTEXT_CORE_PROFILE_BIT_ARB, 0,
            ];
            let create_attribs = dlsym(
                glx.lib,
                b"glXCreateContextAttribsARB\0".as_ptr() as *const c_char,
            );
            if !create_attribs.is_null() {
                let f: unsafe extern "C" fn(
                    *mut c_void, *mut c_void, *mut c_void, c_int, *const c_int,
                ) -> *mut c_void = std::mem::transmute(create_attribs);
                ctx = f(display, chosen, std::ptr::null_mut(), 1, attribs.as_ptr());
            }
            if ctx.is_null() {
                ctx = (glx.create_new_context)(
                    display, chosen, GLX_RGBA_TYPE, std::ptr::null_mut(), 1,
                );
            }
            if ctx.is_null() {
                return Err("could not create a GLX context".to_owned());
            }
            if (glx.make_current)(display, xid as c_ulong, ctx) == 0 {
                (glx.destroy_context)(display, ctx);
                return Err("glXMakeCurrent failed".to_owned());
            }
            let gl = match Gl::load(glx.get_proc, glx.lib) {
                Some(gl) => gl,
                None => {
                    (glx.make_current)(display, 0, std::ptr::null_mut());
                    (glx.destroy_context)(display, ctx);
                    return Err("required OpenGL entry points are missing".to_owned());
                }
            };
            let (prog_pvr2, prog_up, prog_overlay) = match (
                link_gl_program(&gl, VS_PVR2, FS_PVR2),
                link_gl_program(&gl, VS_FULLSCREEN, FS_UPSCALE),
                link_gl_program(&gl, VS_FULLSCREEN, FS_OVERLAY),
            ) {
                (Ok(a), Ok(b), Ok(c)) => (a, b, c),
                (a, b, c) => {
                    for p in [a.ok(), b.ok(), c.ok()].into_iter().flatten() {
                        (gl.glDeleteProgram)(p);
                    }
                    (glx.make_current)(display, 0, std::ptr::null_mut());
                    (glx.destroy_context)(display, ctx);
                    return Err("OpenGL 3.3 shaders unavailable on this driver".to_owned());
                }
            };
            let u_pvr = PvrUniforms {
                screen_w: uniform_loc(&gl, prog_pvr2, b"screen_w\0"),
                screen_h: uniform_loc(&gl, prog_pvr2, b"screen_h\0"),
                alpha_ref: uniform_loc(&gl, prog_pvr2, b"alpha_ref\0"),
                flags: uniform_loc(&gl, prog_pvr2, b"flags\0"),
                tex0: uniform_loc(&gl, prog_pvr2, b"tex0\0"),
            };
            let u_up = UpUniforms {
                src_tex: uniform_loc(&gl, prog_up, b"src_tex\0"),
                depth_tex: uniform_loc(&gl, prog_up, b"depth_tex\0"),
                tex_w: uniform_loc(&gl, prog_up, b"tex_w\0"),
                tex_h: uniform_loc(&gl, prog_up, b"tex_h\0"),
                inv_w: uniform_loc(&gl, prog_up, b"inv_w\0"),
                inv_h: uniform_loc(&gl, prog_up, b"inv_h\0"),
                mode: uniform_loc(&gl, prog_up, b"mode\0"),
                sharpness: uniform_loc(&gl, prog_up, b"sharpness\0"),
                flags: uniform_loc(&gl, prog_up, b"flags\0"),
                uv_scale_y: uniform_loc(&gl, prog_up, b"uv_scale_y\0"),
            };
            let u_ov_tex0 = uniform_loc(&gl, prog_overlay, b"tex0\0");
            let mut samp_linear = 0u32;
            let mut samp_point = 0u32;
            (gl.glGenSamplers)(1, &mut samp_linear);
            (gl.glGenSamplers)(1, &mut samp_point);
            for (s, filt) in [(samp_linear, GL_LINEAR), (samp_point, GL_NEAREST)] {
                (gl.glSamplerParameteri)(s, GL_TEXTURE_MIN_FILTER, filt);
                (gl.glSamplerParameteri)(s, GL_TEXTURE_MAG_FILTER, filt);
                (gl.glSamplerParameteri)(s, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
                (gl.glSamplerParameteri)(s, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
            }
            let mut vao_scene = 0u32;
            let mut vao_fs = 0u32;
            let mut vbo = 0u32;
            (gl.glGenVertexArrays)(1, &mut vao_scene);
            (gl.glGenVertexArrays)(1, &mut vao_fs);
            (gl.glGenBuffers)(1, &mut vbo);
            (gl.glBindVertexArray)(vao_scene);
            (gl.glBindBuffer)(GL_ARRAY_BUFFER, vbo);
            (gl.glBufferData)(GL_ARRAY_BUFFER, 0, std::ptr::null(), GL_DYNAMIC_DRAW);
            (gl.glBindVertexArray)(0);
            (gl.glPixelStorei)(0x0CF5, 1);
            let dummy_tex = create_gl_texture(
                &gl, 1, 1, GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, GL_NEAREST, std::ptr::null(),
            );
            let renderer_ptr = (gl.glGetString)(GL_RENDERER);
            let adapter = if renderer_ptr.is_null() {
                "OpenGL (GLX)".to_owned()
            } else {
                CStr::from_ptr(renderer_ptr as *const c_char)
                    .to_string_lossy()
                    .into_owned()
            };
            let is_nvidia = adapter.to_ascii_uppercase().contains("NVIDIA");
            let info = GpuInfo {
                backend: "GPU OPENGL (GLX)",
                adapter_name: adapter,
                vram_mb: 0,
                is_nvidia,
                dlss: DlssStatus::UnavailableNonNvidia,
            };
            Ok(Self {
                info,
                x11,
                glx,
                gl,
                display,
                xid: xid as c_ulong,
                fallback_w: width.max(1),
                fallback_h: height.max(1),
                context: ctx,
                prog_pvr2,
                prog_up,
                prog_overlay,
                u_pvr,
                u_up,
                u_ov_tex0,
                vao_scene,
                vao_fs,
                vbo,
                vbo_verts: 0,
                samp_linear,
                samp_point,
                scene_fbo: 0,
                scene_tex: 0,
                depth_tex: 0,
                msaa_fbo: 0,
                msaa_color: 0,
                msaa_depth: 0,
                msaa_samples: 1,
                internal_w: 0,
                internal_h: 0,
                fb_tex: 0,
                fb_w: 0,
                fb_h: 0,
                ov_tex: 0,
                ov_w: 0,
                ov_h: 0,
                ov_hash: 0,
                dummy_tex,
                tex_cache: HashMap::new(),
                frame_counter: 0,
                last_scene_id: 0,
                last_msaa: 0,
            })
        }
    }

    unsafe fn window_size(&self) -> (u32, u32) {
        let mut root = 0;
        let (mut x, mut y) = (0, 0);
        let (mut w, mut h, mut border, mut depth) = (0u32, 0u32, 0u32, 0u32);
        if (self.x11.get_geometry)(
            self.display,
            self.xid,
            &mut root,
            &mut x,
            &mut y,
            &mut w,
            &mut h,
            &mut border,
            &mut depth,
        ) != 0
            && w > 0
            && h > 0
        {
            (w, h)
        } else {
            (self.fallback_w, self.fallback_h)
        }
    }

    fn ensure_internal_targets(&mut self, w: u32, h: u32, requested_msaa: u32) -> Result<(), String> {
        let w = w.max(1);
        let h = h.max(1);
        let req = match requested_msaa {
            4.. => 4,
            2 | 3 => 2,
            _ => 1,
        };
        let mut max_samples = 0;
        unsafe { (self.gl.glGetIntegerv)(GL_MAX_SAMPLES, &mut max_samples) };
        let max_samples = max_samples.max(0) as u32;
        let mut msaa = 1;
        for c in [4u32, 2] {
            if c <= req && c <= max_samples {
                msaa = c;
                break;
            }
        }
        if self.internal_w == w
            && self.internal_h == h
            && self.msaa_samples == msaa
            && self.scene_fbo != 0
        {
            return Ok(());
        }
        unsafe {
            let gl = &self.gl;
            if self.scene_fbo != 0 {
                (gl.glDeleteFramebuffers)(1, &self.scene_fbo);
            }
            if self.msaa_fbo != 0 {
                (gl.glDeleteFramebuffers)(1, &self.msaa_fbo);
            }
            if self.scene_tex != 0 {
                (gl.glDeleteTextures)(1, &self.scene_tex);
            }
            if self.depth_tex != 0 {
                (gl.glDeleteTextures)(1, &self.depth_tex);
            }
            if self.msaa_color != 0 {
                (gl.glDeleteRenderbuffers)(1, &self.msaa_color);
            }
            if self.msaa_depth != 0 {
                (gl.glDeleteRenderbuffers)(1, &self.msaa_depth);
            }
            self.scene_fbo = 0;
            self.msaa_fbo = 0;
            self.scene_tex = create_gl_texture(
                gl, w, h, GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, GL_LINEAR, std::ptr::null(),
            );
            self.depth_tex = create_gl_texture(
                gl, w, h, GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, GL_NEAREST,
                std::ptr::null(),
            );
            (gl.glGenFramebuffers)(1, &mut self.scene_fbo);
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, self.scene_fbo);
            (gl.glFramebufferTexture2D)(
                GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, self.scene_tex, 0,
            );
            (gl.glFramebufferTexture2D)(
                GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, self.depth_tex, 0,
            );
            check_fbo(gl, "scene framebuffer")?;
            self.msaa_samples = 1;
            if msaa > 1 {
                (gl.glGenFramebuffers)(1, &mut self.msaa_fbo);
                (gl.glGenRenderbuffers)(1, &mut self.msaa_color);
                (gl.glBindRenderbuffer)(GL_RENDERBUFFER, self.msaa_color);
                (gl.glRenderbufferStorageMultisample)(
                    GL_RENDERBUFFER, msaa as c_int, GL_RGBA8 as u32, w as c_int, h as c_int,
                );
                (gl.glGenRenderbuffers)(1, &mut self.msaa_depth);
                (gl.glBindRenderbuffer)(GL_RENDERBUFFER, self.msaa_depth);
                (gl.glRenderbufferStorageMultisample)(
                    GL_RENDERBUFFER, msaa as c_int, GL_DEPTH_COMPONENT24 as u32, w as c_int, h as c_int,
                );
                (gl.glBindFramebuffer)(GL_FRAMEBUFFER, self.msaa_fbo);
                (gl.glFramebufferRenderbuffer)(
                    GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, self.msaa_color,
                );
                (gl.glFramebufferRenderbuffer)(
                    GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, self.msaa_depth,
                );
                if check_fbo(gl, "msaa framebuffer").is_ok() {
                    self.msaa_samples = msaa;
                } else {
                    (gl.glDeleteFramebuffers)(1, &self.msaa_fbo);
                    (gl.glDeleteRenderbuffers)(1, &self.msaa_color);
                    (gl.glDeleteRenderbuffers)(1, &self.msaa_depth);
                    self.msaa_fbo = 0;
                    self.msaa_color = 0;
                    self.msaa_depth = 0;
                }
            }
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
        }
        self.internal_w = w;
        self.internal_h = h;
        Ok(())
    }
}
