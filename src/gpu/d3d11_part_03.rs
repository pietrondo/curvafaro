fn pvr2_blend_factor(code: u32) -> u32 {
    match code & 7 {
        0 => D3D11_BLEND_ZERO,
        1 => D3D11_BLEND_ONE,
        2 => D3D11_BLEND_DEST_COLOR,
        3 => D3D11_BLEND_INV_DEST_COLOR,
        4 => D3D11_BLEND_SRC_ALPHA,
        5 => D3D11_BLEND_INV_SRC_ALPHA,
        6 => D3D11_BLEND_DEST_ALPHA,
        _ => D3D11_BLEND_INV_DEST_ALPHA,
    }
}

fn pvr2_depth_func(isp: u32) -> u32 {
    match (isp >> 29) & 7 {
        0 => D3D11_COMPARISON_NEVER,
        1 => D3D11_COMPARISON_LESS,
        2 => D3D11_COMPARISON_EQUAL,
        3 => D3D11_COMPARISON_LESS_EQUAL,
        4 => D3D11_COMPARISON_GREATER,
        5 => D3D11_COMPARISON_NOT_EQUAL,
        6 => D3D11_COMPARISON_GREATER_EQUAL,
        _ => D3D11_COMPARISON_ALWAYS,
    }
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

struct CachedGpuTex {
    tex: ComPtr,
    srv: ComPtr,
    width: u32,
    height: u32,
    is_yuv: bool,
    content_gen: u64,
    content_hash: u64,
    last_used: u64,
}

pub struct GpuRenderer {
    info: GpuInfo,
    hwnd: Hwnd,
    device: ComPtr,
    ctx: ComPtr,
    swapchain: ComPtr,
    backbuffer_rtv: ComPtr,
    backbuffer_w: u32,
    backbuffer_h: u32,

    // Offscreen internal-resolution 3D render target + optional MSAA + D32 depth buffer
    scene_tex: ComPtr,
    scene_rtv: ComPtr,
    scene_srv: ComPtr,
    scene_msaa_tex: ComPtr,
    scene_msaa_rtv: ComPtr,
    depth_tex: ComPtr,
    depth_dsv: ComPtr,
    depth_srv: ComPtr,
    depth_msaa_tex: ComPtr,
    depth_msaa_dsv: ComPtr,
    motion_tex: ComPtr,
    motion_rtv: ComPtr,
    motion_srv: ComPtr,
    msaa_samples: u32,
    internal_w: u32,
    internal_h: u32,

    // 2D VRAM framebuffer texture (for FMV / raw VRAM fallback)
    fb_tex: ComPtr,
    fb_srv: ComPtr,
    fb_w: u32,
    fb_h: u32,

    // F9 overlay / FPS HUD texture
    ov_tex: ComPtr,
    ov_srv: ComPtr,
    ov_w: u32,
    ov_h: u32,
    ov_hash: u64,

    // Shaders & input layout
    vs_pvr2: ComPtr,
    ps_pvr2: ComPtr,
    input_layout: ComPtr,
    vs_fs: ComPtr,
    ps_upscale: ComPtr,
    ps_overlay: ComPtr,
    ps_motion: ComPtr,

    // Constant & dynamic vertex buffers
    cb_batch: ComPtr,
    cb_upscale: ComPtr,
    cb_motion: ComPtr,
    camera_tracker: crate::gpu::motion::CameraMotionTracker,
    last_reproj: Option<crate::gpu::motion::Mat4>,
    vb: ComPtr,
    vb_capacity_verts: usize,

    // Pipeline states
    rs_state: ComPtr,
    samp_linear: ComPtr,
    samp_point: ComPtr,
    samp_aniso: ComPtr,
    blend_opaque: ComPtr,
    blend_overlay: ComPtr,
    blend_cache: HashMap<(u32, u32), ComPtr>,
    depth_off: ComPtr,
    depth_cache: HashMap<(u32, bool), ComPtr>,
    tex_cache: HashMap<u64, CachedGpuTex>,
    frame_counter: u64,
    last_scene_id: u64,
}

impl Drop for GpuRenderer {
    fn drop(&mut self) {
        unsafe {
            for (_, t) in self.tex_cache.drain() {
                com_release(t.srv);
                com_release(t.tex);
            }
            for (_, b) in self.blend_cache.drain() {
                com_release(b);
            }
            for (_, d) in self.depth_cache.drain() {
                com_release(d);
            }
            com_release(self.depth_off);
            com_release(self.blend_overlay);
            com_release(self.blend_opaque);
            com_release(self.samp_aniso);
            com_release(self.samp_point);
            com_release(self.samp_linear);
            com_release(self.rs_state);
            com_release(self.vb);
            com_release(self.cb_motion);
            com_release(self.cb_upscale);
            com_release(self.cb_batch);
            com_release(self.ps_motion);
            com_release(self.ps_overlay);
            com_release(self.ps_upscale);
            com_release(self.vs_fs);
            com_release(self.input_layout);
            com_release(self.ps_pvr2);
            com_release(self.vs_pvr2);
            com_release(self.ov_srv);
            com_release(self.ov_tex);
            com_release(self.fb_srv);
            com_release(self.fb_tex);
            com_release(self.motion_srv);
            com_release(self.motion_rtv);
            com_release(self.motion_tex);
            com_release(self.depth_msaa_dsv);
            com_release(self.depth_msaa_tex);
            com_release(self.scene_msaa_rtv);
            com_release(self.scene_msaa_tex);
            com_release(self.depth_srv);
            com_release(self.depth_dsv);
            com_release(self.depth_tex);
            com_release(self.scene_srv);
            com_release(self.scene_rtv);
            com_release(self.scene_tex);
            com_release(self.backbuffer_rtv);
            com_release(self.swapchain);
            com_release(self.ctx);
            com_release(self.device);
        }
    }
}

