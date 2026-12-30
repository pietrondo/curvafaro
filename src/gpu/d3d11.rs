//! Native Windows Direct3D 11 hardware GPU 3D PVR2 renderer & upscaling backend.
//!
//! Zero external crate dependencies: binds directly to Windows `d3d11.dll`,
//! `dxgi.dll`, and `d3dcompiler_47.dll` via Win32 COM vtables so offline local
//! AOT builds (`--locked --offline`) remain self-contained while rendering on
//! NVIDIA GeForce, AMD Radeon, and Intel GPUs up to 4K internal resolution.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::ptr::{null, null_mut};

use crate::dc::pvr2_ta::{GpuVertex, TaScene};
use crate::gpu::{
    compute_viewport, DlssStatus, GpuBackend, GpuInfo, OverlayLayer, PresentConfig, UpscalerMode,
};

type HResult = i32;
type HModule = *mut c_void;
type Hwnd = *mut c_void;
type ComPtr = *mut c_void;

const S_OK: HResult = 0;

// DXGI_FORMAT
const DXGI_FORMAT_UNKNOWN: u32 = 0;
const DXGI_FORMAT_R32G32B32A32_FLOAT: u32 = 2;
const DXGI_FORMAT_R32G32B32_FLOAT: u32 = 6;
const DXGI_FORMAT_R32G32_FLOAT: u32 = 16;
const DXGI_FORMAT_R8G8B8A8_UNORM: u32 = 28;
const DXGI_FORMAT_R16G16_FLOAT: u32 = 34;
const DXGI_FORMAT_R32_TYPELESS: u32 = 39;
const DXGI_FORMAT_D32_FLOAT: u32 = 40;
const DXGI_FORMAT_R32_FLOAT: u32 = 41;
const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;

const D3D11_DSV_DIMENSION_TEXTURE2D: u32 = 3;
const D3D11_SRV_DIMENSION_TEXTURE2D: u32 = 4;

// D3D_DRIVER_TYPE / FEATURE_LEVEL
const D3D_DRIVER_TYPE_UNKNOWN: u32 = 0;
const D3D_DRIVER_TYPE_HARDWARE: u32 = 1;
const D3D_DRIVER_TYPE_WARP: u32 = 5;
const D3D_FEATURE_LEVEL_11_0: u32 = 0xb000;
const D3D11_SDK_VERSION: u32 = 7;

// D3D11_USAGE / BIND / CPU_ACCESS
const D3D11_USAGE_DEFAULT: u32 = 0;
const D3D11_USAGE_IMMUTABLE: u32 = 1;
const D3D11_USAGE_DYNAMIC: u32 = 2;
const D3D11_USAGE_STAGING: u32 = 3;

const D3D11_BIND_VERTEX_BUFFER: u32 = 0x1;
const D3D11_BIND_CONSTANT_BUFFER: u32 = 0x4;
const D3D11_BIND_SHADER_RESOURCE: u32 = 0x8;
const D3D11_BIND_RENDER_TARGET: u32 = 0x20;
const D3D11_BIND_DEPTH_STENCIL: u32 = 0x40;

const D3D11_CPU_ACCESS_WRITE: u32 = 0x1_0000;
const D3D11_CPU_ACCESS_READ: u32 = 0x2_0000;
const D3D11_MAP_READ: u32 = 1;
const D3D11_MAP_WRITE_DISCARD: u32 = 4;

const D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST: u32 = 4;
const D3D11_CLEAR_DEPTH: u32 = 1;

const D3D11_FILL_SOLID: u32 = 3;
const D3D11_CULL_NONE: u32 = 1;

const D3D11_COMPARISON_NEVER: u32 = 1;
const D3D11_COMPARISON_LESS: u32 = 2;
const D3D11_COMPARISON_EQUAL: u32 = 3;
const D3D11_COMPARISON_LESS_EQUAL: u32 = 4;
const D3D11_COMPARISON_GREATER: u32 = 5;
const D3D11_COMPARISON_NOT_EQUAL: u32 = 6;
const D3D11_COMPARISON_GREATER_EQUAL: u32 = 7;
const D3D11_COMPARISON_ALWAYS: u32 = 8;

const D3D11_FILTER_MIN_MAG_MIP_POINT: u32 = 0;
const D3D11_FILTER_MIN_MAG_MIP_LINEAR: u32 = 0x15;
const D3D11_FILTER_ANISOTROPIC: u32 = 0x55;
const D3D11_TEXTURE_ADDRESS_WRAP: u32 = 1;
const D3D11_TEXTURE_ADDRESS_CLAMP: u32 = 3;

const D3D11_BLEND_ZERO: u32 = 1;
const D3D11_BLEND_ONE: u32 = 2;
const D3D11_BLEND_SRC_COLOR: u32 = 3;
const D3D11_BLEND_INV_SRC_COLOR: u32 = 4;
const D3D11_BLEND_SRC_ALPHA: u32 = 5;
const D3D11_BLEND_INV_SRC_ALPHA: u32 = 6;
const D3D11_BLEND_DEST_ALPHA: u32 = 7;
const D3D11_BLEND_INV_DEST_ALPHA: u32 = 8;
const D3D11_BLEND_DEST_COLOR: u32 = 9;
const D3D11_BLEND_INV_DEST_COLOR: u32 = 10;
const D3D11_BLEND_OP_ADD: u32 = 1;

const DXGI_USAGE_RENDER_TARGET_OUTPUT: u32 = 1 << 5;
const DXGI_SWAP_EFFECT_DISCARD: u32 = 0;
const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

const IID_IDXGIFACTORY1: Guid = Guid {
    d1: 0x770a_ae78,
    d2: 0xf26f,
    d3: 0x4dba,
    d4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
};

const IID_ID3D11TEXTURE2D: Guid = Guid {
    d1: 0x6f15_aaf2,
    d2: 0xd208,
    d3: 0x4e89,
    d4: [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c],
};

#[repr(C)]
struct DxgiAdapterDesc1 {
    description: [u16; 128],
    vendor_id: u32,
    device_id: u32,
    sub_sys_id: u32,
    revision: u32,
    dedicated_video_memory: usize,
    dedicated_system_memory: usize,
    shared_system_memory: usize,
    adapter_luid: [u32; 2],
    flags: u32,
}

#[repr(C)]
struct DxgiRational {
    numerator: u32,
    denominator: u32,
}

#[repr(C)]
struct DxgiModeDesc {
    width: u32,
    height: u32,
    refresh_rate: DxgiRational,
    format: u32,
    scanline_ordering: u32,
    scaling: u32,
}

#[repr(C)]
struct DxgiSampleDesc {
    count: u32,
    quality: u32,
}

#[repr(C)]
struct DxgiSwapChainDesc {
    buffer_desc: DxgiModeDesc,
    sample_desc: DxgiSampleDesc,
    buffer_usage: u32,
    buffer_count: u32,
    output_window: Hwnd,
    windowed: i32,
    swap_effect: u32,
    flags: u32,
}

#[repr(C)]
struct D3D11BufferDesc {
    byte_width: u32,
    usage: u32,
    bind_flags: u32,
    cpu_access_flags: u32,
    misc_flags: u32,
    structure_byte_stride: u32,
}

#[repr(C)]
struct D3D11SubresourceData {
    sys_mem: *const c_void,
    sys_mem_pitch: u32,
    sys_mem_slice_pitch: u32,
}

#[repr(C)]
struct D3D11Texture2dDesc {
    width: u32,
    height: u32,
    mip_levels: u32,
    array_size: u32,
    format: u32,
    sample_desc: DxgiSampleDesc,
    usage: u32,
    bind_flags: u32,
    cpu_access_flags: u32,
    misc_flags: u32,
}

#[repr(C)]
struct D3D11InputElementDesc {
    semantic_name: *const c_char,
    semantic_index: u32,
    format: u32,
    input_slot: u32,
    aligned_byte_offset: u32,
    input_slot_class: u32,
    instance_data_step_rate: u32,
}

#[repr(C)]
struct D3D11Viewport {
    top_left_x: f32,
    top_left_y: f32,
    width: f32,
    height: f32,
    min_depth: f32,
    max_depth: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D3D11Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct D3D11MappedSubresource {
    data: *mut c_void,
    row_pitch: u32,
    depth_pitch: u32,
}

#[repr(C)]
struct D3D11RasterizerDesc {
    fill_mode: u32,
    cull_mode: u32,
    front_counter_clockwise: i32,
    depth_bias: i32,
    depth_bias_clamp: f32,
    slope_scaled_depth_bias: f32,
    depth_clip_enable: i32,
    scissor_enable: i32,
    multisample_enable: i32,
    antialiased_line_enable: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D3D11DepthStencilOpDesc {
    stencil_fail_op: u32,
    stencil_depth_fail_op: u32,
    stencil_pass_op: u32,
    stencil_func: u32,
}

#[repr(C)]
struct D3D11DepthStencilDesc {
    depth_enable: i32,
    depth_write_mask: u32,
    depth_func: u32,
    stencil_enable: i32,
    stencil_read_mask: u8,
    stencil_write_mask: u8,
    front_face: D3D11DepthStencilOpDesc,
    back_face: D3D11DepthStencilOpDesc,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D3D11RenderTargetBlendDesc {
    blend_enable: i32,
    src_blend: u32,
    dest_blend: u32,
    blend_op: u32,
    src_blend_alpha: u32,
    dest_blend_alpha: u32,
    blend_op_alpha: u32,
    render_target_write_mask: u8,
}

#[repr(C)]
struct D3D11BlendDesc {
    alpha_to_coverage_enable: i32,
    independent_blend_enable: i32,
    render_target: [D3D11RenderTargetBlendDesc; 8],
}

#[repr(C)]
struct D3D11SamplerDesc {
    filter: u32,
    address_u: u32,
    address_v: u32,
    address_w: u32,
    mip_lod_bias: f32,
    max_anisotropy: u32,
    comparison_func: u32,
    border_color: [f32; 4],
    min_lod: f32,
    max_lod: f32,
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
#[derive(Clone, Copy)]
struct Pvr2BatchCb {
    screen_w: f32,
    screen_h: f32,
    alpha_ref: f32,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D3D11DepthStencilViewDesc {
    format: u32,
    view_dimension: u32,
    flags: u32,
    mip_slice: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D3D11ShaderResourceViewDesc {
    format: u32,
    view_dimension: u32,
    most_detailed_mip: u32,
    mip_levels: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MotionCb {
    reproj: [f32; 16],
    screen_size: [f32; 2],
    valid_history: f32,
    pad0: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UpscaleCb {
    tex_w: f32,
    tex_h: f32,
    inv_w: f32,
    inv_h: f32,
    mode: u32,
    sharpness: f32,
    flags: u32,
    uv_scale_y: f32,
}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> HModule;
    fn FreeLibrary(module: HModule) -> i32;
    fn GetProcAddress(module: HModule, name: *const c_char) -> *const c_void;
}

#[link(name = "user32")]
extern "system" {
    fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
}

type FnCreateDxgiFactory1 = unsafe extern "system" fn(*const Guid, *mut ComPtr) -> HResult;
type FnD3D11CreateDeviceAndSwapChain = unsafe extern "system" fn(
    ComPtr,
    u32,
    HModule,
    u32,
    *const u32,
    u32,
    u32,
    *const DxgiSwapChainDesc,
    *mut ComPtr,
    *mut ComPtr,
    *mut u32,
    *mut ComPtr,
) -> HResult;
type FnD3D11CreateDevice = unsafe extern "system" fn(
    ComPtr,
    u32,
    HModule,
    u32,
    *const u32,
    u32,
    u32,
    *mut ComPtr,
    *mut u32,
    *mut ComPtr,
) -> HResult;
type FnD3DCompile = unsafe extern "system" fn(
    *const c_void,
    usize,
    *const c_char,
    *const c_void,
    *const c_void,
    *const c_char,
    *const c_char,
    u32,
    u32,
    *mut ComPtr,
    *mut ComPtr,
) -> HResult;

#[inline]
unsafe fn vtbl(obj: ComPtr, idx: usize) -> *const c_void {
    let table = *(obj as *const *const *const c_void);
    *table.add(idx)
}

#[inline]
unsafe fn com_release(obj: ComPtr) {
    if !obj.is_null() {
        let f: unsafe extern "system" fn(ComPtr) -> u32 = std::mem::transmute(vtbl(obj, 2));
        f(obj);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Dynamically loaded NVIDIA Streamline (`sl.interposer.dll`) bridge.
/// Remains `None` unless both `sl.interposer.dll` and its required entry points
/// are present on the user's machine. Zero external crates or bundled binaries.
struct StreamlineBridge {
    module: HModule,
    fn_init: *const c_void,
    fn_is_supported: *const c_void,
    fn_shutdown: *const c_void,
}

impl StreamlineBridge {
    fn try_load() -> Option<Self> {
        let dll = wide("sl.interposer.dll");
        let module = unsafe { LoadLibraryW(dll.as_ptr()) };
        if module.is_null() {
            return None;
        }
        let fn_init = unsafe { GetProcAddress(module, c"slInit".as_ptr()) };
        let fn_is_supported = unsafe { GetProcAddress(module, c"slIsFeatureSupported".as_ptr()) };
        let fn_shutdown = unsafe { GetProcAddress(module, c"slShutdown".as_ptr()) };
        if fn_init.is_null() || fn_is_supported.is_null() {
            unsafe { FreeLibrary(module) };
            return None;
        }
        Some(Self {
            module,
            fn_init,
            fn_is_supported,
            fn_shutdown,
        })
    }

    fn is_ready(&self) -> bool {
        !self.module.is_null() && !self.fn_init.is_null() && !self.fn_is_supported.is_null()
    }
}

impl Drop for StreamlineBridge {
    fn drop(&mut self) {
        if !self.module.is_null() {
            let _ = self.fn_shutdown;
            unsafe { FreeLibrary(self.module) };
            self.module = null_mut();
        }
    }
}

fn probe_dlss_runtime(is_nvidia: bool) -> DlssStatus {
    if !is_nvidia {
        return DlssStatus::UnavailableNonNvidia;
    }
    match StreamlineBridge::try_load() {
        Some(bridge) if bridge.is_ready() => DlssStatus::Available,
        _ => DlssStatus::UnavailableNoRuntime,
    }
}

/// Enumerates DXGI adapters and selects the highest-VRAM hardware GPU (preferring discrete NVIDIA/AMD).
fn pick_best_adapter(dxgi_dll: HModule) -> Option<(ComPtr, GpuInfo)> {
    let create_factory: FnCreateDxgiFactory1 = unsafe {
        let p = GetProcAddress(dxgi_dll, c"CreateDXGIFactory1".as_ptr());
        if p.is_null() {
            return None;
        }
        std::mem::transmute(p)
    };
    let mut factory: ComPtr = null_mut();
    if unsafe { create_factory(&IID_IDXGIFACTORY1, &mut factory) } < 0 || factory.is_null() {
        return None;
    }

    let enum_adapters1: unsafe extern "system" fn(ComPtr, u32, *mut ComPtr) -> HResult =
        unsafe { std::mem::transmute(vtbl(factory, 12)) };

    let mut best: Option<(ComPtr, GpuInfo, usize)> = None;
    for i in 0u32..16 {
        let mut adapter: ComPtr = null_mut();
        if unsafe { enum_adapters1(factory, i, &mut adapter) } < 0 || adapter.is_null() {
            break;
        }
        let get_desc1: unsafe extern "system" fn(ComPtr, *mut DxgiAdapterDesc1) -> HResult =
            unsafe { std::mem::transmute(vtbl(adapter, 10)) };
        let mut desc: DxgiAdapterDesc1 = unsafe { std::mem::zeroed() };
        if unsafe { get_desc1(adapter, &mut desc) } < 0 {
            unsafe { com_release(adapter) };
            continue;
        }
        if (desc.flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0 {
            unsafe { com_release(adapter) };
            continue;
        }
        let name_len = desc.description.iter().position(|&c| c == 0).unwrap_or(128);
        let name = String::from_utf16_lossy(&desc.description[..name_len]);
        let is_nvidia = desc.vendor_id == 0x10DE || name.to_ascii_uppercase().contains("NVIDIA");
        let vram_mb = (desc.dedicated_video_memory / (1024 * 1024)) as u32;
        let score = desc.dedicated_video_memory + if is_nvidia { 1 } else { 0 };
        let replace = match &best {
            None => true,
            Some((_, _, best_score)) => score > *best_score,
        };
        if replace {
            if let Some((old, _, _)) = best.take() {
                unsafe { com_release(old) };
            }
            let dlss = probe_dlss_runtime(is_nvidia);
            best = Some((
                adapter,
                GpuInfo {
                    backend: "GPU D3D11",
                    adapter_name: name,
                    vram_mb,
                    is_nvidia,
                    dlss,
                },
                score,
            ));
        } else {
            unsafe { com_release(adapter) };
        }
    }
    unsafe { com_release(factory) };
    best.map(|(a, info, _)| (a, info))
}

const HLSL_PVR2: &str = r#"
cbuffer BatchCB : register(b0) {
    float screen_w;
    float screen_h;
    float alpha_ref;
    uint flags;
};

struct VSIn {
    float3 pos  : POSITION;
    float2 uv   : TEXCOORD0;
    float4 base : COLOR0;
    float4 off  : COLOR1;
};

struct VSOut {
    float4 pos  : SV_Position;
    float2 uv   : TEXCOORD0;
    float4 base : COLOR0;
    float4 off  : COLOR1;
};

VSOut vs_pvr2(VSIn v) {
    VSOut o;
    float ndc_x = (v.pos.x / screen_w) * 2.0 - 1.0;
    float ndc_y = 1.0 - (v.pos.y / screen_h) * 2.0;
    float inv_w = max(v.pos.z, 1e-6);
    float w = 1.0 / inv_w;
    float z_ndc = saturate(inv_w / (1.0 + inv_w));
    o.pos = float4(ndc_x * w, ndc_y * w, z_ndc * w, w);
    o.uv = v.uv;
    o.base = v.base;
    o.off = v.off;
    return o;
}

Texture2D tex0 : register(t0);
SamplerState samp0 : register(s0);

float2 apply_uv(float2 uv, uint f) {
    // clamp_u = bit 8, clamp_v = bit 9, flip_u = bit 6, flip_v = bit 7
    float u = uv.x;
    float v = uv.y;
    if ((f & 256u) != 0u) {
        u = saturate(u);
    } else if ((f & 64u) != 0u) {
        float fu = abs(fmod(u, 2.0));
        u = (fu > 1.0) ? (2.0 - fu) : fu;
    } else {
        u = frac(u);
    }
    if ((f & 512u) != 0u) {
        v = saturate(v);
    } else if ((f & 128u) != 0u) {
        float fv = abs(fmod(v, 2.0));
        v = (fv > 1.0) ? (2.0 - fv) : fv;
    } else {
        v = frac(v);
    }
    return float2(u, v);
}

float4 ps_pvr2(VSOut i) : SV_Target {
    float4 col = i.base;
    bool has_tex = (flags & 1u) != 0u;
    if (has_tex) {
        float2 uv = apply_uv(i.uv, flags);
        float4 tc = tex0.Sample(samp0, uv);
        if ((flags & 1024u) != 0u) {
            // Decode PVR2 YUV422 (R=Y, G=U, B=V) on GPU using Dreamcast BT.601 coefficients.
            float yy = tc.r * 255.0;
            float uu = tc.g * 255.0 - 128.0;
            float vv = tc.b * 255.0 - 128.0;
            tc.r = saturate((yy + 1.375 * vv) / 255.0);
            tc.g = saturate((yy - 0.34375 * uu - 0.6875 * vv) / 255.0);
            tc.b = saturate((yy + 1.71875 * uu) / 255.0);
            tc.a = 1.0;
        }
        if ((flags & 8u) != 0u) {
            tc.a = 1.0;
        }
        uint inst = (flags >> 1u) & 3u;
        if (inst == 0u) {
            // Decal
            col = tc;
        } else if (inst == 1u) {
            // Modulate
            col = float4(tc.rgb * i.base.rgb, tc.a);
        } else if (inst == 2u) {
            // DecalAlpha
            col = float4(tc.rgb * tc.a + i.base.rgb * (1.0 - tc.a), i.base.a);
        } else {
            // ModulateAlpha
            col = tc * i.base;
        }
        if ((flags & 32u) != 0u) {
            col.rgb = saturate(col.rgb + i.off.rgb);
        }
    }
    if ((flags & 16u) != 0u && col.a < alpha_ref) {
        discard;
    }
    return saturate(col);
}
"#;

const HLSL_UPSCALE: &str = r#"
cbuffer UpscaleCB : register(b0) {
    float tex_w;
    float tex_h;
    float inv_w;
    float inv_h;
    uint mode;
    float sharpness;
    uint flags;
    float uv_scale_y;
};

struct FSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

FSOut vs_fullscreen(uint vid : SV_VertexID) {
    FSOut o;
    float2 uv = float2((vid << 1) & 2, vid & 2);
    o.uv = uv;
    o.pos = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    return o;
}

Texture2D src_tex : register(t0);
Texture2D<float> depth_tex : register(t1);
SamplerState lin_samp : register(s0);
SamplerState pt_samp  : register(s1);

float luma(float3 c) {
    return dot(c, float3(0.299, 0.587, 0.114));
}

float4 cubic_weights(float f) {
    float f2 = f * f;
    float f3 = f2 * f;
    return float4(
        -0.5 * f3 + f2 - 0.5 * f,
         1.5 * f3 - 2.5 * f2 + 1.0,
        -1.5 * f3 + 2.0 * f2 + 0.5 * f,
         0.5 * f3 - 0.5 * f2
    );
}

float4 sample_bicubic(float2 uv) {
    float2 coord = uv * float2(tex_w, tex_h) - 0.5;
    float2 f = frac(coord);
    float2 base = (floor(coord) + 0.5) * float2(inv_w, inv_h);
    float4 wx = cubic_weights(f.x);
    float4 wy = cubic_weights(f.y);
    float4 sum = 0.0;
    float3 mn = 1.0;
    float3 mx = 0.0;
    [unroll]
    for (int y = -1; y <= 2; y++) {
        float4 row = 0.0;
        [unroll]
        for (int x = -1; x <= 2; x++) {
            float2 p = base + float2(x * inv_w, y * inv_h);
            float4 s = src_tex.Sample(pt_samp, saturate(p));
            if (x >= 0 && x <= 1 && y >= 0 && y <= 1) {
                mn = min(mn, s.rgb);
                mx = max(mx, s.rgb);
            }
            row += s * wx[x + 1];
        }
        sum += row * wy[y + 1];
    }
    return float4(clamp(sum.rgb, mn, mx), 1.0);
}

// Edge-directed EASU-inspired base + Robust Contrast Adaptive Sharpening (RCAS).
// Keeps car contours, decals, and road markings sharp with minimal ringing.
float4 sample_fsr_rcas(float2 uv, float sharp) {
    float3 c  = src_tex.Sample(lin_samp, uv).rgb;
    float3 n  = src_tex.Sample(lin_samp, saturate(uv + float2(0.0, -inv_h))).rgb;
    float3 s  = src_tex.Sample(lin_samp, saturate(uv + float2(0.0,  inv_h))).rgb;
    float3 w  = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, 0.0))).rgb;
    float3 e  = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w, 0.0))).rgb;
    float3 nw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, -inv_h))).rgb;
    float3 ne = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w, -inv_h))).rgb;
    float3 sw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w,  inv_h))).rgb;
    float3 se = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w,  inv_h))).rgb;

    // Subtle edge-directed anti-aliasing along dominant diagonals/axes (cars & fences).
    float ln = luma(n); float ls = luma(s); float lw = luma(w); float le = luma(e);
    float d_diag1 = abs(luma(nw) - luma(se));
    float d_diag2 = abs(luma(ne) - luma(sw));
    float d_hv    = abs(ln - ls) + abs(lw - le);
    float3 diag_avg = (d_diag1 < d_diag2) ? 0.5 * (nw + se) : 0.5 * (ne + sw);
    float dir_w = saturate((d_hv - min(d_diag1, d_diag2)) * 1.5) * 0.18;
    float3 base = lerp(c, diag_avg, dir_w);

    float3 mn = min(c, min(min(n, s), min(w, e)));
    float3 mx = max(c, max(max(n, s), max(w, e)));

    float3 amp = saturate(min(mn, 1.0 - mx) / max(mx, 1e-4));
    amp = sqrt(amp);
    float peak = lerp(-0.10, -0.24, saturate(sharp));
    float3 weight = amp * peak;
    float3 out_c = (base + (n + s + w + e) * weight) / (1.0 + 4.0 * weight);
    return float4(clamp(out_c, mn, mx), 1.0);
}

// NVIDIA NIS-style directional luminance-adaptive edge sharpening with anti-ringing clamp.
float4 sample_nis(float2 uv, float sharp) {
    float3 c  = src_tex.Sample(lin_samp, uv).rgb;
    float3 n  = src_tex.Sample(lin_samp, saturate(uv + float2(0.0, -inv_h))).rgb;
    float3 s  = src_tex.Sample(lin_samp, saturate(uv + float2(0.0,  inv_h))).rgb;
    float3 w  = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, 0.0))).rgb;
    float3 e  = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w, 0.0))).rgb;
    float3 nw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, -inv_h))).rgb;
    float3 se = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w,  inv_h))).rgb;
    float3 blur = (n + s + w + e) * 0.25;
    float3 detail = c - blur;
    float edge = abs(luma(n) - luma(s)) + abs(luma(w) - luma(e)) + 0.5 * abs(luma(nw) - luma(se));
    float gain = saturate(sharp) * (0.7 + 0.65 * saturate(edge * 3.5));
    float3 mn = min(c, min(min(n, s), min(w, e)));
    float3 mx = max(c, max(max(n, s), max(w, e)));
    return float4(clamp(c + detail * gain, mn, mx), 1.0);
}

float lanczos_weight(float x) {
    float ax = abs(x);
    if (ax < 1e-4) return 1.0;
    if (ax >= 3.0) return 0.0;
    float pix = 3.14159265 * ax;
    return (sin(pix) / pix) * (sin(pix / 3.0) / (pix / 3.0));
}

float4 sample_lanczos3(float2 uv) {
    float2 coord = uv * float2(tex_w, tex_h) - 0.5;
    float2 f = frac(coord);
    float2 base = (floor(coord) + 0.5) * float2(inv_w, inv_h);
    float3 sum = 0.0;
    float3 mn = 1.0;
    float3 mx = 0.0;
    float wsum = 0.0;
    [unroll]
    for (int y = -2; y <= 3; y++) {
        float wy = lanczos_weight(float(y) - f.y);
        [unroll]
        for (int x = -2; x <= 3; x++) {
            float wx = lanczos_weight(float(x) - f.x);
            float w = wx * wy;
            float2 p = saturate(base + float2(x * inv_w, y * inv_h));
            float3 s = src_tex.Sample(pt_samp, p).rgb;
            if (x >= 0 && x <= 1 && y >= 0 && y <= 1) {
                mn = min(mn, s);
                mx = max(mx, s);
            }
            sum += s * w;
            wsum += w;
        }
    }
    float3 out_c = sum / max(wsum, 1e-5);
    return float4(clamp(out_c, mn, mx), 1.0);
}

// Edge-aware diagonal smoothing inspired by xBRZ / Eagle for crisp UI and low-res textures.
float4 sample_xbrz(float2 uv) {
    float3 c  = src_tex.Sample(pt_samp, uv).rgb;
    float3 n  = src_tex.Sample(pt_samp, saturate(uv + float2(0.0, -inv_h))).rgb;
    float3 s  = src_tex.Sample(pt_samp, saturate(uv + float2(0.0,  inv_h))).rgb;
    float3 w  = src_tex.Sample(pt_samp, saturate(uv + float2(-inv_w, 0.0))).rgb;
    float3 e  = src_tex.Sample(pt_samp, saturate(uv + float2( inv_w, 0.0))).rgb;
    float3 nw = src_tex.Sample(pt_samp, saturate(uv + float2(-inv_w, -inv_h))).rgb;
    float3 ne = src_tex.Sample(pt_samp, saturate(uv + float2( inv_w, -inv_h))).rgb;
    float3 sw = src_tex.Sample(pt_samp, saturate(uv + float2(-inv_w,  inv_h))).rgb;
    float3 se = src_tex.Sample(pt_samp, saturate(uv + float2( inv_w,  inv_h))).rgb;

    float ln = luma(n); float ls = luma(s); float lw = luma(w); float le = luma(e);
    float d1 = abs(ln - lw) + abs(ls - le) + abs(luma(nw) - luma(se)) * 0.5;
    float d2 = abs(ln - le) + abs(ls - lw) + abs(luma(ne) - luma(sw)) * 0.5;
    float3 diag1 = (nw + se) * 0.5;
    float3 diag2 = (ne + sw) * 0.5;
    float3 lin = src_tex.Sample(lin_samp, uv).rgb;
    float k = saturate(abs(d1 - d2) * 3.0);
    float3 edge_mix = (d1 < d2) ? lerp(c, diag1, 0.35 * k) : lerp(c, diag2, 0.35 * k);
    return float4(saturate(lerp(lin, edge_mix, 0.65)), 1.0);
}

// Soft CRT scanline + subtle shadow-mask triad + gentle vignette.
float4 sample_crt(float2 uv, float sharp) {
    float3 c = sample_fsr_rcas(uv, sharp).rgb;
    float scan = sin(uv.y * tex_h * 3.14159265 * 2.0);
    float scan_mul = lerp(1.0, 0.84 + 0.16 * (0.5 + 0.5 * scan), 0.75);
    float triad = fmod(floor(uv.x * tex_w * 3.0), 3.0);
    float3 mask = (triad < 1.0) ? float3(1.04, 0.96, 0.96)
                : (triad < 2.0) ? float3(0.96, 1.04, 0.96)
                                : float3(0.96, 0.96, 1.04);
    float2 centered = uv * 2.0 - 1.0;
    float vig = 1.0 - dot(centered, centered) * 0.08;
    return float4(saturate(c * scan_mul * mask * vig), 1.0);
}

// Compact single-pass FXAA luma-gradient edge antialiasing.
float3 apply_fxaa(float2 uv, float3 c) {
    float3 nw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, -inv_h))).rgb;
    float3 ne = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w, -inv_h))).rgb;
    float3 sw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w,  inv_h))).rgb;
    float3 se = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w,  inv_h))).rgb;
    float lm = luma(c);
    float lnw = luma(nw); float lne = luma(ne); float lsw = luma(sw); float lse = luma(se);
    float lmin = min(lm, min(min(lnw, lne), min(lsw, lse)));
    float lmax = max(lm, max(max(lnw, lne), max(lsw, lse)));
    float2 dir;
    dir.x = -((lnw + lne) - (lsw + lse));
    dir.y =  ((lnw + lsw) - (lne + lse));
    float dir_reduce = max((lnw + lne + lsw + lse) * (0.25 * 0.125), 1.0 / 128.0);
    float rcp = 1.0 / (min(abs(dir.x), abs(dir.y)) + dir_reduce);
    dir = clamp(dir * rcp, float2(-8.0, -8.0), float2(8.0, 8.0)) * float2(inv_w, inv_h);
    float3 rgb_a = 0.5 * (
        src_tex.Sample(lin_samp, saturate(uv + dir * (1.0 / 3.0 - 0.5))).rgb +
        src_tex.Sample(lin_samp, saturate(uv + dir * (2.0 / 3.0 - 0.5))).rgb
    );
    float3 rgb_b = rgb_a * 0.5 + 0.25 * (
        src_tex.Sample(lin_samp, saturate(uv + dir * -0.5)).rgb +
        src_tex.Sample(lin_samp, saturate(uv + dir *  0.5)).rgb
    );
    float lb = luma(rgb_b);
    return (lb < lmin || lb > lmax) ? rgb_a : rgb_b;
}

float3 aces_tonemap(float3 x) {
    // Narkowicz fitted ACES filmic tone-mapping curve.
    return saturate((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14));
}

float3 sample_bloom(float2 uv) {
    float2 o1 = float2(inv_w * 2.0, inv_h * 2.0);
    float2 o2 = float2(inv_w * 4.5, inv_h * 4.5);
    float3 acc = 0.0;
    float2 offs[8] = {
        float2( o1.x,  0.0), float2(-o1.x,  0.0),
        float2( 0.0,  o1.y), float2( 0.0, -o1.y),
        float2( o2.x,  o2.y), float2(-o2.x,  o2.y),
        float2( o2.x, -o2.y), float2(-o2.x, -o2.y)
    };
    [unroll]
    for (int k = 0; k < 8; k++) {
        float3 s = src_tex.Sample(lin_samp, saturate(uv + offs[k])).rgb;
        float lm = luma(s);
        float bright = saturate((lm - 0.72) / 0.28);
        acc += s * (bright * bright);
    }
    return acc * (1.0 / 8.0);
}

float3 apply_cinematic_fx(float2 uv, float3 c, bool has_depth) {
    // 1) Soft atmospheric horizon haze using D32 depth (skip near cars & HUD).
    if (has_depth) {
        float z_ndc = depth_tex.Sample(pt_samp, uv).r;
        // Dreamcast z_ndc = inv_w / (1 + inv_w): distant track geometry sits near 0.0.
        float fog = saturate((0.065 - z_ndc) / 0.065) * 0.22;
        float3 fog_col = float3(0.56, 0.64, 0.76);
        c = lerp(c, fog_col, fog);
    }
    // 2) Bloom halo around bright headlights, brake lights, sun & reflections.
    float3 bloom = sample_bloom(uv);
    c += bloom * 0.42;
    // 3) Subtle ACES filmic tone mapping + contrast & saturation polish.
    float3 mapped = aces_tonemap(c * 1.12);
    mapped = saturate((mapped - 0.5) * 1.06 + 0.5);
    float lm = luma(mapped);
    mapped = saturate(lerp(float3(lm, lm, lm), mapped, 1.08));
    return mapped;
}

float4 ps_upscale(FSOut i) : SV_Target {
    float2 uv = float2(i.uv.x, (i.uv.y - 0.5) * uv_scale_y + 0.5);
    float4 out_c;
    if (mode == 0u || mode == 5u) {
        out_c = sample_fsr_rcas(uv, sharpness);
    } else if (mode == 1u) {
        out_c = sample_nis(uv, sharpness);
    } else if (mode == 2u) {
        out_c = sample_bicubic(uv);
    } else if (mode == 4u) {
        out_c = float4(src_tex.Sample(pt_samp, uv).rgb, 1.0);
    } else if (mode == 6u) {
        out_c = sample_lanczos3(uv);
    } else if (mode == 7u) {
        out_c = sample_crt(uv, sharpness);
    } else if (mode == 8u) {
        out_c = sample_xbrz(uv);
    } else {
        out_c = float4(src_tex.Sample(lin_samp, uv).rgb, 1.0);
    }
    if ((flags & 1u) != 0u) {
        out_c.rgb = apply_fxaa(uv, out_c.rgb);
    }
    if ((flags & 2u) != 0u) {
        out_c.rgb = apply_cinematic_fx(uv, out_c.rgb, (flags & 4u) != 0u);
    }
    return float4(saturate(out_c.rgb), 1.0);
}

float4 ps_overlay(FSOut i) : SV_Target {
    return src_tex.Sample(lin_samp, i.uv);
}
"#;

fn compile_shader(
    compile: FnD3DCompile,
    source: &str,
    entry: &std::ffi::CStr,
    target: &std::ffi::CStr,
) -> Result<ComPtr, String> {
    let mut blob: ComPtr = null_mut();
    let mut err: ComPtr = null_mut();
    let hr = unsafe {
        compile(
            source.as_ptr() as *const c_void,
            source.len(),
            null(),
            null(),
            null(),
            entry.as_ptr(),
            target.as_ptr(),
            1 << 15, // D3DCOMPILE_OPTIMIZATION_LEVEL3
            0,
            &mut blob,
            &mut err,
        )
    };
    if hr < 0 || blob.is_null() {
        let msg = if !err.is_null() {
            let get_ptr: unsafe extern "system" fn(ComPtr) -> *const c_void =
                unsafe { std::mem::transmute(vtbl(err, 3)) };
            let get_sz: unsafe extern "system" fn(ComPtr) -> usize =
                unsafe { std::mem::transmute(vtbl(err, 4)) };
            let ptr = unsafe { get_ptr(err) } as *const u8;
            let sz = unsafe { get_sz(err) };
            let s = unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(ptr, sz)).into_owned() };
            unsafe { com_release(err) };
            s
        } else {
            format!("HRESULT 0x{:08x}", hr as u32)
        };
        return Err(format!("HLSL compile ({entry:?}) failed: {msg}"));
    }
    unsafe { com_release(err) };
    Ok(blob)
}

fn blob_bytes(blob: ComPtr) -> (*const c_void, usize) {
    unsafe {
        let get_ptr: unsafe extern "system" fn(ComPtr) -> *const c_void =
            std::mem::transmute(vtbl(blob, 3));
        let get_sz: unsafe extern "system" fn(ComPtr) -> usize =
            std::mem::transmute(vtbl(blob, 4));
        (get_ptr(blob), get_sz(blob))
    }
}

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

impl GpuRenderer {
    pub fn probe_info() -> GpuInfo {
        let dxgi = unsafe { LoadLibraryW(wide("dxgi.dll").as_ptr()) };
        if !dxgi.is_null() {
            if let Some((adapter, info)) = pick_best_adapter(dxgi) {
                unsafe { com_release(adapter) };
                return info;
            }
        }
        GpuInfo {
            backend: "CPU SOFTWARE",
            adapter_name: "No D3D11 Hardware Adapter".to_owned(),
            vram_mb: 0,
            is_nvidia: false,
            dlss: DlssStatus::UnavailableNonNvidia,
        }
    }

    pub fn for_hwnd(hwnd: Hwnd, width: u32, height: u32) -> Result<Self, String> {
        Self::init_internal(Some((hwnd, width.max(64), height.max(64))))
    }

    fn init_offscreen_for_test() -> Result<Self, String> {
        Self::init_internal(None)
    }

    fn init_internal(window: Option<(Hwnd, u32, u32)>) -> Result<Self, String> {
        let d3d11 = unsafe { LoadLibraryW(wide("d3d11.dll").as_ptr()) };
        let dxgi = unsafe { LoadLibraryW(wide("dxgi.dll").as_ptr()) };
        let compiler = unsafe { LoadLibraryW(wide("d3dcompiler_47.dll").as_ptr()) };
        if d3d11.is_null() || dxgi.is_null() || compiler.is_null() {
            return Err("Missing Windows Direct3D 11 runtime DLLs.".to_owned());
        }

        let compile_fn: FnD3DCompile = unsafe {
            let p = GetProcAddress(compiler, c"D3DCompile".as_ptr());
            if p.is_null() {
                return Err("D3DCompile entry point not found.".to_owned());
            }
            std::mem::transmute(p)
        };

        let picked = pick_best_adapter(dxgi);
        let (adapter, info) = match picked {
            Some((a, info)) => (a, info),
            None => (
                null_mut(),
                GpuInfo {
                    backend: "GPU D3D11 (WARP)",
                    adapter_name: "Microsoft Basic Render Driver".to_owned(),
                    vram_mb: 0,
                    is_nvidia: false,
                    dlss: DlssStatus::UnavailableNonNvidia,
                },
            ),
        };

        let driver_type = if !adapter.is_null() {
            D3D_DRIVER_TYPE_UNKNOWN
        } else if window.is_some() {
            D3D_DRIVER_TYPE_HARDWARE
        } else {
            D3D_DRIVER_TYPE_WARP
        };

        let feature_levels = [D3D_FEATURE_LEVEL_11_0];
        let mut device: ComPtr = null_mut();
        let mut ctx: ComPtr = null_mut();
        let mut swapchain: ComPtr = null_mut();
        let mut fl = 0u32;

        let (hwnd, bb_w, bb_h) = match window {
            Some((h, w, hh)) => {
                let create_fn: FnD3D11CreateDeviceAndSwapChain = unsafe {
                    let p = GetProcAddress(d3d11, c"D3D11CreateDeviceAndSwapChain".as_ptr());
                    if p.is_null() {
                        com_release(adapter);
                        return Err("D3D11CreateDeviceAndSwapChain not found.".to_owned());
                    }
                    std::mem::transmute(p)
                };
                let sc_desc = DxgiSwapChainDesc {
                    buffer_desc: DxgiModeDesc {
                        width: w,
                        height: hh,
                        refresh_rate: DxgiRational {
                            numerator: 60,
                            denominator: 1,
                        },
                        format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        scanline_ordering: 0,
                        scaling: 0,
                    },
                    sample_desc: DxgiSampleDesc {
                        count: 1,
                        quality: 0,
                    },
                    buffer_usage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    buffer_count: 2,
                    output_window: h,
                    windowed: 1,
                    swap_effect: DXGI_SWAP_EFFECT_DISCARD,
                    flags: 0,
                };
                let hr = unsafe {
                    create_fn(
                        adapter,
                        driver_type,
                        null_mut(),
                        0,
                        feature_levels.as_ptr(),
                        feature_levels.len() as u32,
                        D3D11_SDK_VERSION,
                        &sc_desc,
                        &mut swapchain,
                        &mut device,
                        &mut fl,
                        &mut ctx,
                    )
                };
                unsafe { com_release(adapter) };
                if hr < 0 || device.is_null() || ctx.is_null() || swapchain.is_null() {
                    return Err(format!("D3D11CreateDeviceAndSwapChain failed (0x{:08x})", hr as u32));
                }
                (h, w, hh)
            }
            None => {
                let create_fn: FnD3D11CreateDevice = unsafe {
                    let p = GetProcAddress(d3d11, c"D3D11CreateDevice".as_ptr());
                    if p.is_null() {
                        com_release(adapter);
                        return Err("D3D11CreateDevice not found.".to_owned());
                    }
                    std::mem::transmute(p)
                };
                let mut hr = unsafe {
                    create_fn(
                        adapter,
                        driver_type,
                        null_mut(),
                        0,
                        feature_levels.as_ptr(),
                        feature_levels.len() as u32,
                        D3D11_SDK_VERSION,
                        &mut device,
                        &mut fl,
                        &mut ctx,
                    )
                };
                if hr < 0 && driver_type != D3D_DRIVER_TYPE_WARP {
                    hr = unsafe {
                        create_fn(
                            null_mut(),
                            D3D_DRIVER_TYPE_WARP,
                            null_mut(),
                            0,
                            feature_levels.as_ptr(),
                            feature_levels.len() as u32,
                            D3D11_SDK_VERSION,
                            &mut device,
                            &mut fl,
                            &mut ctx,
                        )
                    };
                }
                unsafe { com_release(adapter) };
                if hr < 0 || device.is_null() || ctx.is_null() {
                    return Err(format!("D3D11CreateDevice failed (0x{:08x})", hr as u32));
                }
                (null_mut(), 640, 480)
            }
        };

        // Compile all HLSL shaders.
        let vs_pvr2_blob = compile_shader(compile_fn, HLSL_PVR2, c"vs_pvr2", c"vs_5_0")?;
        let ps_pvr2_blob = compile_shader(compile_fn, HLSL_PVR2, c"ps_pvr2", c"ps_5_0")?;
        let vs_fs_blob = compile_shader(compile_fn, HLSL_UPSCALE, c"vs_fullscreen", c"vs_5_0")?;
        let ps_up_blob = compile_shader(compile_fn, HLSL_UPSCALE, c"ps_upscale", c"ps_5_0")?;
        let ps_ov_blob = compile_shader(compile_fn, HLSL_UPSCALE, c"ps_overlay", c"ps_5_0")?;
        let ps_motion_blob = compile_shader(
            compile_fn,
            crate::gpu::motion::HLSL_MOTION_REPROJECTION,
            c"ps_motion",
            c"ps_5_0",
        )?;

        let create_vs: unsafe extern "system" fn(
            ComPtr,
            *const c_void,
            usize,
            ComPtr,
            *mut ComPtr,
        ) -> HResult = unsafe { std::mem::transmute(vtbl(device, 12)) };
        let create_ps: unsafe extern "system" fn(
            ComPtr,
            *const c_void,
            usize,
            ComPtr,
            *mut ComPtr,
        ) -> HResult = unsafe { std::mem::transmute(vtbl(device, 15)) };
        let create_il: unsafe extern "system" fn(
            ComPtr,
            *const D3D11InputElementDesc,
            u32,
            *const c_void,
            usize,
            *mut ComPtr,
        ) -> HResult = unsafe { std::mem::transmute(vtbl(device, 11)) };

        let mut vs_pvr2 = null_mut();
        let mut ps_pvr2 = null_mut();
        let mut input_layout = null_mut();
        let mut vs_fs = null_mut();
        let mut ps_upscale = null_mut();
        let mut ps_overlay = null_mut();
        let mut ps_motion = null_mut();

        unsafe {
            let (p, n) = blob_bytes(vs_pvr2_blob);
            let hr = create_vs(device, p, n, null_mut(), &mut vs_pvr2);
            if hr < 0 {
                return Err(format!("CreateVertexShader(pvr2) failed: 0x{:08x}", hr as u32));
            }
            let elements = [
                D3D11InputElementDesc {
                    semantic_name: c"POSITION".as_ptr(),
                    semantic_index: 0,
                    format: DXGI_FORMAT_R32G32B32_FLOAT,
                    input_slot: 0,
                    aligned_byte_offset: 0,
                    input_slot_class: 0,
                    instance_data_step_rate: 0,
                },
                D3D11InputElementDesc {
                    semantic_name: c"TEXCOORD".as_ptr(),
                    semantic_index: 0,
                    format: DXGI_FORMAT_R32G32_FLOAT,
                    input_slot: 0,
                    aligned_byte_offset: 12,
                    input_slot_class: 0,
                    instance_data_step_rate: 0,
                },
                D3D11InputElementDesc {
                    semantic_name: c"COLOR".as_ptr(),
                    semantic_index: 0,
                    format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                    input_slot: 0,
                    aligned_byte_offset: 20,
                    input_slot_class: 0,
                    instance_data_step_rate: 0,
                },
                D3D11InputElementDesc {
                    semantic_name: c"COLOR".as_ptr(),
                    semantic_index: 1,
                    format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                    input_slot: 0,
                    aligned_byte_offset: 36,
                    input_slot_class: 0,
                    instance_data_step_rate: 0,
                },
            ];
            let hr = create_il(
                device,
                elements.as_ptr(),
                elements.len() as u32,
                p,
                n,
                &mut input_layout,
            );
            com_release(vs_pvr2_blob);
            if hr < 0 {
                return Err(format!("CreateInputLayout failed: 0x{:08x}", hr as u32));
            }

            let (p, n) = blob_bytes(ps_pvr2_blob);
            let hr = create_ps(device, p, n, null_mut(), &mut ps_pvr2);
            com_release(ps_pvr2_blob);
            if hr < 0 {
                return Err(format!("CreatePixelShader(pvr2) failed: 0x{:08x}", hr as u32));
            }

            let (p, n) = blob_bytes(vs_fs_blob);
            let hr = create_vs(device, p, n, null_mut(), &mut vs_fs);
            com_release(vs_fs_blob);
            if hr < 0 {
                return Err(format!("CreateVertexShader(fs) failed: 0x{:08x}", hr as u32));
            }

            let (p, n) = blob_bytes(ps_up_blob);
            let hr = create_ps(device, p, n, null_mut(), &mut ps_upscale);
            com_release(ps_up_blob);
            if hr < 0 {
                return Err(format!("CreatePixelShader(upscale) failed: 0x{:08x}", hr as u32));
            }

            let (p, n) = blob_bytes(ps_ov_blob);
            let hr = create_ps(device, p, n, null_mut(), &mut ps_overlay);
            com_release(ps_ov_blob);
            if hr < 0 {
                return Err(format!("CreatePixelShader(overlay) failed: 0x{:08x}", hr as u32));
            }

            let (p, n) = blob_bytes(ps_motion_blob);
            let hr = create_ps(device, p, n, null_mut(), &mut ps_motion);
            com_release(ps_motion_blob);
            if hr < 0 {
                return Err(format!("CreatePixelShader(motion) failed: 0x{:08x}", hr as u32));
            }
        }

        let cb_batch = Self::create_buffer(
            device,
            std::mem::size_of::<Pvr2BatchCb>() as u32,
            D3D11_USAGE_DYNAMIC,
            D3D11_BIND_CONSTANT_BUFFER,
            D3D11_CPU_ACCESS_WRITE,
        )?;
        let cb_upscale = Self::create_buffer(
            device,
            std::mem::size_of::<UpscaleCb>() as u32,
            D3D11_USAGE_DYNAMIC,
            D3D11_BIND_CONSTANT_BUFFER,
            D3D11_CPU_ACCESS_WRITE,
        )?;
        let cb_motion = Self::create_buffer(
            device,
            std::mem::size_of::<MotionCb>() as u32,
            D3D11_USAGE_DYNAMIC,
            D3D11_BIND_CONSTANT_BUFFER,
            D3D11_CPU_ACCESS_WRITE,
        )?;

        let rs_state = Self::create_rasterizer_state(device)?;
        let samp_linear = Self::create_sampler(device, D3D11_FILTER_MIN_MAG_MIP_LINEAR, 1)?;
        let samp_point = Self::create_sampler(device, D3D11_FILTER_MIN_MAG_MIP_POINT, 1)?;
        let samp_aniso = Self::create_sampler(device, D3D11_FILTER_ANISOTROPIC, 16)?;
        let blend_opaque = Self::create_blend_state(device, false, D3D11_BLEND_ONE, D3D11_BLEND_ZERO)?;
        let blend_overlay = Self::create_blend_state(
            device,
            true,
            D3D11_BLEND_SRC_ALPHA,
            D3D11_BLEND_INV_SRC_ALPHA,
        )?;
        let depth_off = Self::create_depth_state(device, false, false, D3D11_COMPARISON_ALWAYS)?;

        let mut renderer = Self {
            info,
            hwnd,
            device,
            ctx,
            swapchain,
            backbuffer_rtv: null_mut(),
            backbuffer_w: bb_w,
            backbuffer_h: bb_h,
            scene_tex: null_mut(),
            scene_rtv: null_mut(),
            scene_srv: null_mut(),
            scene_msaa_tex: null_mut(),
            scene_msaa_rtv: null_mut(),
            depth_tex: null_mut(),
            depth_dsv: null_mut(),
            depth_srv: null_mut(),
            depth_msaa_tex: null_mut(),
            depth_msaa_dsv: null_mut(),
            motion_tex: null_mut(),
            motion_rtv: null_mut(),
            motion_srv: null_mut(),
            msaa_samples: 1,
            internal_w: 0,
            internal_h: 0,
            fb_tex: null_mut(),
            fb_srv: null_mut(),
            fb_w: 0,
            fb_h: 0,
            ov_tex: null_mut(),
            ov_srv: null_mut(),
            ov_w: 0,
            ov_h: 0,
            ov_hash: 0,
            vs_pvr2,
            ps_pvr2,
            input_layout,
            vs_fs,
            ps_upscale,
            ps_overlay,
            ps_motion,
            cb_batch,
            cb_upscale,
            cb_motion,
            camera_tracker: crate::gpu::motion::CameraMotionTracker::new(),
            last_reproj: None,
            vb: null_mut(),
            vb_capacity_verts: 0,
            rs_state,
            samp_linear,
            samp_point,
            samp_aniso,
            blend_opaque,
            blend_overlay,
            blend_cache: HashMap::new(),
            depth_off,
            depth_cache: HashMap::new(),
            tex_cache: HashMap::new(),
            frame_counter: 0,
            last_scene_id: 0,
        };
        if !renderer.swapchain.is_null() {
            renderer.rebuild_backbuffer_rtv()?;
        }
        renderer.ensure_internal_targets(1280, 960, 1)?;
        Ok(renderer)
    }

    fn create_buffer(
        device: ComPtr,
        byte_width: u32,
        usage: u32,
        bind_flags: u32,
        cpu_access_flags: u32,
    ) -> Result<ComPtr, String> {
        let desc = D3D11BufferDesc {
            byte_width,
            usage,
            bind_flags,
            cpu_access_flags,
            misc_flags: 0,
            structure_byte_stride: 0,
        };
        let create: unsafe extern "system" fn(
            ComPtr,
            *const D3D11BufferDesc,
            *const D3D11SubresourceData,
            *mut ComPtr,
        ) -> HResult = unsafe { std::mem::transmute(vtbl(device, 3)) };
        let mut out = null_mut();
        let hr = unsafe { create(device, &desc, null(), &mut out) };
        if hr < 0 || out.is_null() {
            return Err(format!("CreateBuffer failed: 0x{:08x}", hr as u32));
        }
        Ok(out)
    }

    fn create_rasterizer_state(device: ComPtr) -> Result<ComPtr, String> {
        let desc = D3D11RasterizerDesc {
            fill_mode: D3D11_FILL_SOLID,
            cull_mode: D3D11_CULL_NONE,
            front_counter_clockwise: 0,
            depth_bias: 0,
            depth_bias_clamp: 0.0,
            slope_scaled_depth_bias: 0.0,
            depth_clip_enable: 0,
            scissor_enable: 1,
            multisample_enable: 0,
            antialiased_line_enable: 0,
        };
        let create: unsafe extern "system" fn(ComPtr, *const D3D11RasterizerDesc, *mut ComPtr) -> HResult =
            unsafe { std::mem::transmute(vtbl(device, 22)) };
        let mut out = null_mut();
        let hr = unsafe { create(device, &desc, &mut out) };
        if hr < 0 || out.is_null() {
            return Err(format!("CreateRasterizerState failed: 0x{:08x}", hr as u32));
        }
        Ok(out)
    }

    fn create_sampler(device: ComPtr, filter: u32, max_anisotropy: u32) -> Result<ComPtr, String> {
        let desc = D3D11SamplerDesc {
            filter,
            address_u: D3D11_TEXTURE_ADDRESS_CLAMP,
            address_v: D3D11_TEXTURE_ADDRESS_CLAMP,
            address_w: D3D11_TEXTURE_ADDRESS_CLAMP,
            mip_lod_bias: 0.0,
            max_anisotropy,
            comparison_func: D3D11_COMPARISON_NEVER,
            border_color: [0.0; 4],
            min_lod: 0.0,
            max_lod: f32::MAX,
        };
        let create: unsafe extern "system" fn(ComPtr, *const D3D11SamplerDesc, *mut ComPtr) -> HResult =
            unsafe { std::mem::transmute(vtbl(device, 23)) };
        let mut out = null_mut();
        let hr = unsafe { create(device, &desc, &mut out) };
        if hr < 0 || out.is_null() {
            return Err(format!("CreateSamplerState failed: 0x{:08x}", hr as u32));
        }
        Ok(out)
    }

    fn create_blend_state(
        device: ComPtr,
        enable: bool,
        src: u32,
        dst: u32,
    ) -> Result<ComPtr, String> {
        let rt = D3D11RenderTargetBlendDesc {
            blend_enable: i32::from(enable),
            src_blend: src,
            dest_blend: dst,
            blend_op: D3D11_BLEND_OP_ADD,
            src_blend_alpha: D3D11_BLEND_ONE,
            dest_blend_alpha: D3D11_BLEND_INV_SRC_ALPHA,
            blend_op_alpha: D3D11_BLEND_OP_ADD,
            render_target_write_mask: 0x0F,
        };
        let desc = D3D11BlendDesc {
            alpha_to_coverage_enable: 0,
            independent_blend_enable: 0,
            render_target: [rt; 8],
        };
        let create: unsafe extern "system" fn(ComPtr, *const D3D11BlendDesc, *mut ComPtr) -> HResult =
            unsafe { std::mem::transmute(vtbl(device, 20)) };
        let mut out = null_mut();
        let hr = unsafe { create(device, &desc, &mut out) };
        if hr < 0 || out.is_null() {
            return Err(format!("CreateBlendState failed: 0x{:08x}", hr as u32));
        }
        Ok(out)
    }

    fn create_depth_state(
        device: ComPtr,
        enable: bool,
        write: bool,
        func: u32,
    ) -> Result<ComPtr, String> {
        let op = D3D11DepthStencilOpDesc {
            stencil_fail_op: 1,
            stencil_depth_fail_op: 1,
            stencil_pass_op: 1,
            stencil_func: D3D11_COMPARISON_ALWAYS,
        };
        let desc = D3D11DepthStencilDesc {
            depth_enable: i32::from(enable),
            depth_write_mask: u32::from(write),
            depth_func: func,
            stencil_enable: 0,
            stencil_read_mask: 0xFF,
            stencil_write_mask: 0xFF,
            front_face: op,
            back_face: op,
        };
        let create: unsafe extern "system" fn(ComPtr, *const D3D11DepthStencilDesc, *mut ComPtr) -> HResult =
            unsafe { std::mem::transmute(vtbl(device, 21)) };
        let mut out = null_mut();
        let hr = unsafe { create(device, &desc, &mut out) };
        if hr < 0 || out.is_null() {
            return Err(format!("CreateDepthStencilState failed: 0x{:08x}", hr as u32));
        }
        Ok(out)
    }

    fn rebuild_backbuffer_rtv(&mut self) -> Result<(), String> {
        unsafe {
            com_release(self.backbuffer_rtv);
            self.backbuffer_rtv = null_mut();
            let get_buf: unsafe extern "system" fn(ComPtr, u32, *const Guid, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.swapchain, 9));
            let mut bb: ComPtr = null_mut();
            let hr = get_buf(self.swapchain, 0, &IID_ID3D11TEXTURE2D, &mut bb);
            if hr < 0 || bb.is_null() {
                return Err(format!("SwapChain::GetBuffer failed: 0x{:08x}", hr as u32));
            }
            let create_rtv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.device, 9));
            let hr = create_rtv(self.device, bb, null(), &mut self.backbuffer_rtv);
            com_release(bb);
            if hr < 0 || self.backbuffer_rtv.is_null() {
                return Err(format!("CreateRenderTargetView(backbuffer) failed: 0x{:08x}", hr as u32));
            }
        }
        Ok(())
    }

    fn sync_window_size(&mut self) -> Result<(), String> {
        if self.hwnd.is_null() || self.swapchain.is_null() {
            return Ok(());
        }
        let mut rc = Rect {
            left: 0,
            top: 0,
            right: self.backbuffer_w as i32,
            bottom: self.backbuffer_h as i32,
        };
        let (w, h) = unsafe {
            if GetClientRect(self.hwnd, &mut rc) != 0 && rc.right > rc.left && rc.bottom > rc.top {
                ((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32)
            } else {
                (self.backbuffer_w, self.backbuffer_h)
            }
        };
        if w == self.backbuffer_w && h == self.backbuffer_h {
            return Ok(());
        }
        unsafe {
            let om_set_rt: unsafe extern "system" fn(ComPtr, u32, *const ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 33));
            om_set_rt(self.ctx, 0, null(), null_mut());
            com_release(self.backbuffer_rtv);
            self.backbuffer_rtv = null_mut();
            let resize: unsafe extern "system" fn(ComPtr, u32, u32, u32, u32, u32) -> HResult =
                std::mem::transmute(vtbl(self.swapchain, 13));
            let hr = resize(self.swapchain, 0, w, h, DXGI_FORMAT_UNKNOWN, 0);
            if hr < 0 {
                return Err(format!("SwapChain::ResizeBuffers failed: 0x{:08x}", hr as u32));
            }
        }
        self.backbuffer_w = w;
        self.backbuffer_h = h;
        self.rebuild_backbuffer_rtv()
    }

    unsafe fn query_msaa_quality(device: ComPtr, format: u32, count: u32) -> u32 {
        if count <= 1 {
            return 1;
        }
        // ID3D11Device::CheckMultisampleQualityLevels = vtable slot 30 (SDK d3d11.h).
        let check_msaa: unsafe extern "system" fn(ComPtr, u32, u32, *mut u32) -> HResult =
            std::mem::transmute(vtbl(device, 30));
        let mut levels = 0u32;
        if check_msaa(device, format, count, &mut levels) >= 0 {
            levels
        } else {
            0
        }
    }

    fn pick_supported_msaa(&self, requested: u32) -> u32 {
        let req = match requested {
            4.. => 4,
            2 | 3 => 2,
            _ => 1,
        };
        for &c in &[4u32, 2, 1] {
            if c > req {
                continue;
            }
            if c == 1 {
                return 1;
            }
            unsafe {
                let cq = Self::query_msaa_quality(self.device, DXGI_FORMAT_R8G8B8A8_UNORM, c);
                let dq = Self::query_msaa_quality(self.device, DXGI_FORMAT_D32_FLOAT, c);
                if cq > 0 && dq > 0 {
                    return c;
                }
            }
        }
        1
    }

    fn ensure_internal_targets(&mut self, w: u32, h: u32, requested_msaa: u32) -> Result<(), String> {
        let w = w.clamp(320, 3840);
        let h = h.clamp(240, 2160);
        let msaa = self.pick_supported_msaa(requested_msaa);
        if self.internal_w == w && self.internal_h == h && self.msaa_samples == msaa && !self.scene_rtv.is_null() {
            return Ok(());
        }
        unsafe {
            com_release(self.scene_srv);
            com_release(self.scene_rtv);
            com_release(self.scene_tex);
            com_release(self.scene_msaa_rtv);
            com_release(self.scene_msaa_tex);
            com_release(self.motion_srv);
            com_release(self.motion_rtv);
            com_release(self.motion_tex);
            com_release(self.depth_srv);
            com_release(self.depth_dsv);
            com_release(self.depth_tex);
            com_release(self.depth_msaa_dsv);
            com_release(self.depth_msaa_tex);
            self.scene_srv = null_mut();
            self.scene_rtv = null_mut();
            self.scene_tex = null_mut();
            self.scene_msaa_rtv = null_mut();
            self.scene_msaa_tex = null_mut();
            self.motion_srv = null_mut();
            self.motion_rtv = null_mut();
            self.motion_tex = null_mut();
            self.depth_srv = null_mut();
            self.depth_dsv = null_mut();
            self.depth_tex = null_mut();
            self.depth_msaa_dsv = null_mut();
            self.depth_msaa_tex = null_mut();

            let create_tex: unsafe extern "system" fn(
                ComPtr,
                *const D3D11Texture2dDesc,
                *const D3D11SubresourceData,
                *mut ComPtr,
            ) -> HResult = std::mem::transmute(vtbl(self.device, 5));
            let create_rtv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.device, 9));
            let create_srv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.device, 7));
            let create_dsv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.device, 10));

            let color_desc = D3D11Texture2dDesc {
                width: w,
                height: h,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_DEFAULT,
                bind_flags: D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE,
                cpu_access_flags: 0,
                misc_flags: 0,
            };
            let hr = create_tex(self.device, &color_desc, null(), &mut self.scene_tex);
            if hr < 0 {
                return Err(format!("CreateTexture2D(scene) failed: 0x{:08x}", hr as u32));
            }
            if create_rtv(self.device, self.scene_tex, null(), &mut self.scene_rtv) < 0 {
                return Err("CreateRenderTargetView(scene) failed".to_owned());
            }
            if create_srv(self.device, self.scene_tex, null(), &mut self.scene_srv) < 0 {
                return Err("CreateShaderResourceView(scene) failed".to_owned());
            }

            let depth_desc = D3D11Texture2dDesc {
                width: w,
                height: h,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_R32_TYPELESS,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_DEFAULT,
                bind_flags: D3D11_BIND_DEPTH_STENCIL | D3D11_BIND_SHADER_RESOURCE,
                cpu_access_flags: 0,
                misc_flags: 0,
            };
            let hr = create_tex(self.device, &depth_desc, null(), &mut self.depth_tex);
            if hr < 0 {
                return Err(format!("CreateTexture2D(depth) failed: 0x{:08x}", hr as u32));
            }
            let dsv_desc = D3D11DepthStencilViewDesc {
                format: DXGI_FORMAT_D32_FLOAT,
                view_dimension: D3D11_DSV_DIMENSION_TEXTURE2D,
                flags: 0,
                mip_slice: 0,
            };
            if create_dsv(self.device, self.depth_tex, &dsv_desc as *const _ as *const c_void, &mut self.depth_dsv) < 0 {
                return Err("CreateDepthStencilView(depth) failed".to_owned());
            }
            let depth_srv_desc = D3D11ShaderResourceViewDesc {
                format: DXGI_FORMAT_R32_FLOAT,
                view_dimension: D3D11_SRV_DIMENSION_TEXTURE2D,
                most_detailed_mip: 0,
                mip_levels: 1,
            };
            if create_srv(self.device, self.depth_tex, &depth_srv_desc as *const _ as *const c_void, &mut self.depth_srv) < 0 {
                return Err("CreateShaderResourceView(depth) failed".to_owned());
            }

            let motion_desc = D3D11Texture2dDesc {
                width: w,
                height: h,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_R16G16_FLOAT,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_DEFAULT,
                bind_flags: D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE,
                cpu_access_flags: 0,
                misc_flags: 0,
            };
            if create_tex(self.device, &motion_desc, null(), &mut self.motion_tex) >= 0 {
                let _ = create_rtv(self.device, self.motion_tex, null(), &mut self.motion_rtv);
                let _ = create_srv(self.device, self.motion_tex, null(), &mut self.motion_srv);
            }

            if msaa > 1 {
                let msaa_color_desc = D3D11Texture2dDesc {
                    sample_desc: DxgiSampleDesc { count: msaa, quality: 0 },
                    bind_flags: D3D11_BIND_RENDER_TARGET,
                    ..color_desc
                };
                if create_tex(self.device, &msaa_color_desc, null(), &mut self.scene_msaa_tex) < 0
                    || create_rtv(self.device, self.scene_msaa_tex, null(), &mut self.scene_msaa_rtv) < 0
                {
                    com_release(self.scene_msaa_rtv);
                    com_release(self.scene_msaa_tex);
                    self.scene_msaa_rtv = null_mut();
                    self.scene_msaa_tex = null_mut();
                    self.msaa_samples = 1;
                    self.internal_w = w;
                    self.internal_h = h;
                    return Ok(());
                }
                let msaa_depth_desc = D3D11Texture2dDesc {
                    format: DXGI_FORMAT_D32_FLOAT,
                    bind_flags: D3D11_BIND_DEPTH_STENCIL,
                    sample_desc: DxgiSampleDesc { count: msaa, quality: 0 },
                    ..depth_desc
                };
                if create_tex(self.device, &msaa_depth_desc, null(), &mut self.depth_msaa_tex) < 0
                    || create_dsv(self.device, self.depth_msaa_tex, null(), &mut self.depth_msaa_dsv) < 0
                {
                    com_release(self.scene_msaa_rtv);
                    com_release(self.scene_msaa_tex);
                    com_release(self.depth_msaa_dsv);
                    com_release(self.depth_msaa_tex);
                    self.scene_msaa_rtv = null_mut();
                    self.scene_msaa_tex = null_mut();
                    self.depth_msaa_dsv = null_mut();
                    self.depth_msaa_tex = null_mut();
                    self.msaa_samples = 1;
                    self.internal_w = w;
                    self.internal_h = h;
                    return Ok(());
                }
            }
        }
        self.msaa_samples = msaa;
        self.internal_w = w;
        self.internal_h = h;
        Ok(())
    }

    fn ensure_dynamic_tex(
        device: ComPtr,
        tex: &mut ComPtr,
        srv: &mut ComPtr,
        cur_w: &mut u32,
        cur_h: &mut u32,
        w: u32,
        h: u32,
    ) -> Result<(), String> {
        if *cur_w == w && *cur_h == h && !tex.is_null() {
            return Ok(());
        }
        unsafe {
            com_release(*srv);
            com_release(*tex);
            *srv = null_mut();
            *tex = null_mut();
            let create_tex: unsafe extern "system" fn(
                ComPtr,
                *const D3D11Texture2dDesc,
                *const D3D11SubresourceData,
                *mut ComPtr,
            ) -> HResult = std::mem::transmute(vtbl(device, 5));
            let create_srv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(device, 7));
            let desc = D3D11Texture2dDesc {
                width: w,
                height: h,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_DYNAMIC,
                bind_flags: D3D11_BIND_SHADER_RESOURCE,
                cpu_access_flags: D3D11_CPU_ACCESS_WRITE,
                misc_flags: 0,
            };
            if create_tex(device, &desc, null(), tex) < 0 {
                return Err("CreateTexture2D(dynamic) failed".to_owned());
            }
            if create_srv(device, *tex, null(), srv) < 0 {
                return Err("CreateShaderResourceView(dynamic) failed".to_owned());
            }
        }
        *cur_w = w;
        *cur_h = h;
        Ok(())
    }

    fn upload_argb_texture(ctx: ComPtr, tex: ComPtr, pixels: &[u32], w: u32, h: u32, force_opaque: bool) {
        unsafe {
            let map: unsafe extern "system" fn(
                ComPtr,
                ComPtr,
                u32,
                u32,
                u32,
                *mut D3D11MappedSubresource,
            ) -> HResult = std::mem::transmute(vtbl(ctx, 14));
            let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(ctx, 15));
            let mut mapped = D3D11MappedSubresource {
                data: null_mut(),
                row_pitch: 0,
                depth_pitch: 0,
            };
            if map(ctx, tex, 0, D3D11_MAP_WRITE_DISCARD, 0, &mut mapped) < 0 || mapped.data.is_null() {
                return;
            }
            let w_usize = w as usize;
            let h_usize = h as usize;
            for y in 0..h_usize {
                let row_dst = (mapped.data as *mut u8).add(y * mapped.row_pitch as usize) as *mut u32;
                let src_start = y * w_usize;
                if src_start + w_usize <= pixels.len() {
                    if force_opaque {
                        for x in 0..w_usize {
                            *row_dst.add(x) = pixels[src_start + x] | 0xFF00_0000;
                        }
                    } else {
                        std::ptr::copy_nonoverlapping(pixels.as_ptr().add(src_start), row_dst, w_usize);
                    }
                }
            }
            unmap(ctx, tex, 0);
        }
    }

    fn write_cb<T: Copy>(&self, cb: ComPtr, value: &T) {
        unsafe {
            let map: unsafe extern "system" fn(
                ComPtr,
                ComPtr,
                u32,
                u32,
                u32,
                *mut D3D11MappedSubresource,
            ) -> HResult = std::mem::transmute(vtbl(self.ctx, 14));
            let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 15));
            let mut mapped = D3D11MappedSubresource {
                data: null_mut(),
                row_pitch: 0,
                depth_pitch: 0,
            };
            if map(self.ctx, cb, 0, D3D11_MAP_WRITE_DISCARD, 0, &mut mapped) >= 0 && !mapped.data.is_null() {
                std::ptr::copy_nonoverlapping(value as *const T as *const u8, mapped.data as *mut u8, std::mem::size_of::<T>());
                unmap(self.ctx, cb, 0);
            }
        }
    }

    fn ensure_vertex_buffer(&mut self, vertices: &[GpuVertex]) -> Result<(), String> {
        if vertices.is_empty() {
            return Ok(());
        }
        if vertices.len() > self.vb_capacity_verts {
            unsafe { com_release(self.vb) };
            self.vb = null_mut();
            let cap = vertices.len().next_power_of_two().max(4096);
            self.vb = Self::create_buffer(
                self.device,
                (cap * std::mem::size_of::<GpuVertex>()) as u32,
                D3D11_USAGE_DYNAMIC,
                D3D11_BIND_VERTEX_BUFFER,
                D3D11_CPU_ACCESS_WRITE,
            )?;
            self.vb_capacity_verts = cap;
        }
        unsafe {
            let map: unsafe extern "system" fn(
                ComPtr,
                ComPtr,
                u32,
                u32,
                u32,
                *mut D3D11MappedSubresource,
            ) -> HResult = std::mem::transmute(vtbl(self.ctx, 14));
            let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 15));
            let mut mapped = D3D11MappedSubresource {
                data: null_mut(),
                row_pitch: 0,
                depth_pitch: 0,
            };
            let hr = map(self.ctx, self.vb, 0, D3D11_MAP_WRITE_DISCARD, 0, &mut mapped);
            if hr < 0 || mapped.data.is_null() {
                return Err(format!("Map(VB) failed: 0x{:08x}", hr as u32));
            }
            std::ptr::copy_nonoverlapping(
                vertices.as_ptr() as *const u8,
                mapped.data as *mut u8,
                vertices.len() * std::mem::size_of::<GpuVertex>(),
            );
            unmap(self.ctx, self.vb, 0);
        }
        Ok(())
    }

    fn upload_scene_textures(&mut self, scene: &TaScene) {
        self.frame_counter += 1;
        if self.tex_cache.len() > 512 {
            let cutoff = self.frame_counter.saturating_sub(120);
            self.tex_cache.retain(|_, t| {
                if t.last_used < cutoff {
                    unsafe {
                        com_release(t.srv);
                        com_release(t.tex);
                    }
                    false
                } else {
                    true
                }
            });
        }
        for (&key, tex) in &scene.textures {
            if tex.width == 0 || tex.height == 0 || tex.rgba.len() < (tex.width * tex.height * 4) as usize {
                continue;
            }
            if let Some(entry) = self.tex_cache.get_mut(&key) {
                entry.last_used = self.frame_counter;
                if entry.width == tex.width && entry.height == tex.height {
                    if tex.content_gen != 0 && entry.content_gen == tex.content_gen {
                        continue;
                    }
                    let content_hash = if tex.content_gen == 0 { hash_rgba(&tex.rgba) } else { 0 };
                    let changed = if tex.content_gen != 0 {
                        entry.content_gen != tex.content_gen
                    } else {
                        entry.content_hash != content_hash
                    };
                    if changed {
                        unsafe {
                            let update_subres: unsafe extern "system" fn(
                                ComPtr,
                                ComPtr,
                                u32,
                                *const c_void,
                                *const c_void,
                                u32,
                                u32,
                            ) = std::mem::transmute(vtbl(self.ctx, 48));
                            update_subres(
                                self.ctx,
                                entry.tex,
                                0,
                                null(),
                                tex.rgba.as_ptr() as *const c_void,
                                tex.width * 4,
                                0,
                            );
                        }
                        entry.is_yuv = tex.is_yuv;
                        entry.content_gen = tex.content_gen;
                        entry.content_hash = content_hash;
                    }
                    continue;
                }
                if let Some(old) = self.tex_cache.remove(&key) {
                    unsafe {
                        com_release(old.srv);
                        com_release(old.tex);
                    }
                }
            }
            let content_hash = if tex.content_gen == 0 { hash_rgba(&tex.rgba) } else { 0 };
            unsafe {
                let create_tex: unsafe extern "system" fn(
                    ComPtr,
                    *const D3D11Texture2dDesc,
                    *const D3D11SubresourceData,
                    *mut ComPtr,
                ) -> HResult = std::mem::transmute(vtbl(self.device, 5));
                let create_srv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                    std::mem::transmute(vtbl(self.device, 7));
                let desc = D3D11Texture2dDesc {
                    width: tex.width,
                    height: tex.height,
                    mip_levels: 1,
                    array_size: 1,
                    format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                    usage: D3D11_USAGE_DEFAULT,
                    bind_flags: D3D11_BIND_SHADER_RESOURCE,
                    cpu_access_flags: 0,
                    misc_flags: 0,
                };
                let init = D3D11SubresourceData {
                    sys_mem: tex.rgba.as_ptr() as *const c_void,
                    sys_mem_pitch: tex.width * 4,
                    sys_mem_slice_pitch: 0,
                };
                let mut gtex = null_mut();
                if create_tex(self.device, &desc, &init, &mut gtex) < 0 || gtex.is_null() {
                    continue;
                }
                let mut gsrv = null_mut();
                if create_srv(self.device, gtex, null(), &mut gsrv) < 0 || gsrv.is_null() {
                    com_release(gtex);
                    continue;
                }
                self.tex_cache.insert(
                    key,
                    CachedGpuTex {
                        tex: gtex,
                        srv: gsrv,
                        width: tex.width,
                        height: tex.height,
                        is_yuv: tex.is_yuv,
                        content_gen: tex.content_gen,
                        content_hash,
                        last_used: self.frame_counter,
                    },
                );
            }
        }
    }

    fn get_or_create_blend(&mut self, src: u32, dst: u32) -> ComPtr {
        if let Some(&b) = self.blend_cache.get(&(src, dst)) {
            return b;
        }
        let b = Self::create_blend_state(self.device, true, src, dst)
            .unwrap_or(self.blend_opaque);
        self.blend_cache.insert((src, dst), b);
        b
    }

    fn get_or_create_depth(&mut self, func: u32, write: bool) -> ComPtr {
        if let Some(&d) = self.depth_cache.get(&(func, write)) {
            return d;
        }
        let d = Self::create_depth_state(self.device, true, write, func)
            .unwrap_or(self.depth_off);
        self.depth_cache.insert((func, write), d);
        d
    }

    fn render_3d_scene_to_internal(&mut self, scene: &TaScene, aniso_16x: bool) -> Result<(), String> {
        self.upload_scene_textures(scene);
        self.ensure_vertex_buffer(&scene.vertices)?;

        let iw = self.internal_w;
        let ih = self.internal_h;
        let sx = iw as f32 / scene.width.max(1) as f32;
        let sy = ih as f32 / scene.height.max(1) as f32;

        unsafe {
            let om_set_rt: unsafe extern "system" fn(ComPtr, u32, *const ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 33));
            let clear_rtv: unsafe extern "system" fn(ComPtr, ComPtr, *const f32) =
                std::mem::transmute(vtbl(self.ctx, 50));
            let clear_dsv: unsafe extern "system" fn(ComPtr, ComPtr, u32, f32, u8) =
                std::mem::transmute(vtbl(self.ctx, 53));
            let rs_set_state: unsafe extern "system" fn(ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 43));
            let rs_set_vp: unsafe extern "system" fn(ComPtr, u32, *const D3D11Viewport) =
                std::mem::transmute(vtbl(self.ctx, 44));
            let rs_set_scissor: unsafe extern "system" fn(ComPtr, u32, *const D3D11Rect) =
                std::mem::transmute(vtbl(self.ctx, 45));
            let ia_set_il: unsafe extern "system" fn(ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 17));
            let ia_set_vb: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr, *const u32, *const u32) =
                std::mem::transmute(vtbl(self.ctx, 18));
            let ia_set_topo: unsafe extern "system" fn(ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 24));
            let vs_set: unsafe extern "system" fn(ComPtr, ComPtr, *const ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 11));
            let ps_set: unsafe extern "system" fn(ComPtr, ComPtr, *const ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 9));
            let vs_set_cb: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 7));
            let ps_set_cb: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 16));
            let ps_set_srv: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 8));
            let ps_set_samp: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 10));
            let om_set_blend: unsafe extern "system" fn(ComPtr, ComPtr, *const f32, u32) =
                std::mem::transmute(vtbl(self.ctx, 35));
            let om_set_depth: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 36));
            let draw: unsafe extern "system" fn(ComPtr, u32, u32) =
                std::mem::transmute(vtbl(self.ctx, 13));

            let null_srv: ComPtr = null_mut();
            ps_set_srv(self.ctx, 0, 1, &null_srv);

            let target_rtv = if self.msaa_samples > 1 && !self.scene_msaa_rtv.is_null() {
                self.scene_msaa_rtv
            } else {
                self.scene_rtv
            };
            let target_dsv = if self.msaa_samples > 1 && !self.depth_msaa_dsv.is_null() {
                self.depth_msaa_dsv
            } else {
                self.depth_dsv
            };
            om_set_rt(self.ctx, 1, &target_rtv, target_dsv);
            clear_rtv(self.ctx, target_rtv, scene.bg_color.as_ptr());
            let clear_z = (scene.bg_depth.max(0.0) / (1.0 + scene.bg_depth.max(0.0))).clamp(0.0, 1.0);
            clear_dsv(self.ctx, target_dsv, D3D11_CLEAR_DEPTH, clear_z, 0);

            if scene.vertices.is_empty() || scene.batches.is_empty() {
                if self.msaa_samples > 1 && !self.scene_msaa_tex.is_null() {
                    let resolve: unsafe extern "system" fn(ComPtr, ComPtr, u32, ComPtr, u32, u32) =
                        std::mem::transmute(vtbl(self.ctx, 57));
                    resolve(self.ctx, self.scene_tex, 0, self.scene_msaa_tex, 0, DXGI_FORMAT_R8G8B8A8_UNORM);
                }
                return Ok(());
            }

            let vp = D3D11Viewport {
                top_left_x: 0.0,
                top_left_y: 0.0,
                width: iw as f32,
                height: ih as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            rs_set_state(self.ctx, self.rs_state);
            rs_set_vp(self.ctx, 1, &vp);
            ia_set_il(self.ctx, self.input_layout);
            let stride = std::mem::size_of::<GpuVertex>() as u32;
            let offset = 0u32;
            ia_set_vb(self.ctx, 0, 1, &self.vb, &stride, &offset);
            ia_set_topo(self.ctx, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            vs_set(self.ctx, self.vs_pvr2, null(), 0);
            ps_set(self.ctx, self.ps_pvr2, null(), 0);
            vs_set_cb(self.ctx, 0, 1, &self.cb_batch);
            ps_set_cb(self.ctx, 0, 1, &self.cb_batch);

            let full_scissor = D3D11Rect {
                left: 0,
                top: 0,
                right: iw as i32,
                bottom: ih as i32,
            };
            let blend_factor = [1.0f32; 4];
            let screen_w_f = scene.width.max(1) as f32;
            let screen_h_f = scene.height.max(1) as f32;
            let mut last_scissor: Option<[i32; 4]> = None;
            let mut last_depth: ComPtr = null_mut();
            let mut last_blend: ComPtr = null_mut();
            let mut last_srv: ComPtr = null_mut();
            let mut srv_bound = true; // null_srv was just bound above
            let mut last_samp: ComPtr = null_mut();
            let mut last_flags: Option<u32> = None;

            for batch in &scene.batches {
                if batch.count == 0 {
                    continue;
                }
                let scissor = match batch.clip {
                    Some([x0, y0, x1, y1]) => D3D11Rect {
                        left: ((x0 as f32 * sx).floor() as i32).clamp(0, iw as i32),
                        top: ((y0 as f32 * sy).floor() as i32).clamp(0, ih as i32),
                        right: (((x1 + 1) as f32 * sx).ceil() as i32).clamp(0, iw as i32),
                        bottom: (((y1 + 1) as f32 * sy).ceil() as i32).clamp(0, ih as i32),
                    },
                    None => full_scissor,
                };
                let sc_key = [scissor.left, scissor.top, scissor.right, scissor.bottom];
                if last_scissor != Some(sc_key) {
                    rs_set_scissor(self.ctx, 1, &scissor);
                    last_scissor = Some(sc_key);
                }

                let zwrite = (batch.isp & (1 << 26)) == 0;
                let zfunc = pvr2_depth_func(batch.isp);
                let depth_st = self.get_or_create_depth(zfunc, zwrite);
                if depth_st != last_depth {
                    om_set_depth(self.ctx, depth_st, 0);
                    last_depth = depth_st;
                }

                let blend_st = if batch.list == 2 {
                    let src = pvr2_blend_factor((batch.tsp >> 29) & 7);
                    let dst = pvr2_blend_factor((batch.tsp >> 26) & 7);
                    self.get_or_create_blend(src, dst)
                } else {
                    self.blend_opaque
                };
                if blend_st != last_blend {
                    om_set_blend(self.ctx, blend_st, blend_factor.as_ptr(), 0xFFFF_FFFF);
                    last_blend = blend_st;
                }

                let (tex_srv, tex_is_yuv) = batch
                    .tex_key
                    .and_then(|k| self.tex_cache.get(&k).map(|t| (t.srv, t.is_yuv)))
                    .unwrap_or((null_mut(), false));
                if !srv_bound || tex_srv != last_srv {
                    ps_set_srv(self.ctx, 0, 1, &tex_srv);
                    last_srv = tex_srv;
                    srv_bound = true;
                }

                let filter = (batch.tsp >> 13) & 3;
                let samp = if filter == 0 {
                    self.samp_point
                } else if aniso_16x {
                    self.samp_aniso
                } else {
                    self.samp_linear
                };
                if samp != last_samp {
                    ps_set_samp(self.ctx, 0, 1, &samp);
                    last_samp = samp;
                }

                let mut flags = 0u32;
                if !tex_srv.is_null() {
                    flags |= 1;
                }
                flags |= ((batch.tsp >> 6) & 3) << 1; // shading inst
                if (batch.tsp & (1 << 19)) != 0 {
                    flags |= 1 << 3; // ignore_tex_alpha
                }
                if batch.list == 4 {
                    flags |= 1 << 4; // punch-through alpha test
                }
                if (batch.pcw & 4) != 0 {
                    flags |= 1 << 5; // offset specular color
                }
                if (batch.tsp & (1 << 18)) != 0 {
                    flags |= 1 << 6; // flip_u
                }
                if (batch.tsp & (1 << 17)) != 0 {
                    flags |= 1 << 7; // flip_v
                }
                if (batch.tsp & (1 << 16)) != 0 {
                    flags |= 1 << 8; // clamp_u
                }
                if (batch.tsp & (1 << 15)) != 0 {
                    flags |= 1 << 9; // clamp_v
                }
                if tex_is_yuv {
                    flags |= 1 << 10; // GPU YUV422 -> RGB decode
                }
                if last_flags != Some(flags) {
                    let cb = Pvr2BatchCb {
                        screen_w: screen_w_f,
                        screen_h: screen_h_f,
                        alpha_ref: scene.alpha_ref,
                        flags,
                    };
                    self.write_cb(self.cb_batch, &cb);
                    last_flags = Some(flags);
                }
                draw(self.ctx, batch.count, batch.start);
            }
            if self.msaa_samples > 1 && !self.scene_msaa_tex.is_null() {
                // ID3D11DeviceContext::ResolveSubresource = vtable slot 57 (SDK d3d11.h).
                let resolve: unsafe extern "system" fn(ComPtr, ComPtr, u32, ComPtr, u32, u32) =
                    std::mem::transmute(vtbl(self.ctx, 57));
                resolve(self.ctx, self.scene_tex, 0, self.scene_msaa_tex, 0, DXGI_FORMAT_R8G8B8A8_UNORM);
            }
        }
        Ok(())
    }

    /// Returns the live `R16G16_FLOAT` motion-vector SRV for optional temporal upscalers (e.g. Streamline/DLSS).
    pub fn motion_srv(&self) -> *mut c_void {
        self.motion_srv
    }

    /// Returns the live `R32_FLOAT` depth buffer SRV for optional temporal upscalers (e.g. Streamline/DLSS).
    pub fn depth_srv(&self) -> *mut c_void {
        self.depth_srv
    }

    /// Updates the live SH-4 camera matrix used for `R16G16_FLOAT` motion-vector reprojection.
    pub fn update_camera_matrix(&mut self, view: Option<crate::gpu::motion::Mat4>) {
        self.last_reproj = match view {
            Some(m) => self.camera_tracker.update(m),
            None => {
                self.camera_tracker.reset();
                None
            }
        };
    }

    /// Runs the fullscreen `ps_motion` pass writing per-pixel UV motion vectors to `motion_tex` (`RG16F`).
    /// Skipped gracefully when MSAA is active (single-sample `depth_srv` is not populated).
    fn run_motion_pass(&mut self) {
        if self.msaa_samples > 1
            || self.motion_rtv.is_null()
            || self.depth_srv.is_null()
            || self.ps_motion.is_null()
        {
            return;
        }
        let (reproj, valid) = match self.last_reproj {
            Some(m) => (m, 1.0f32),
            None => (crate::gpu::motion::IDENTITY, 0.0f32),
        };
        let cb = MotionCb {
            reproj,
            screen_size: [self.internal_w.max(1) as f32, self.internal_h.max(1) as f32],
            valid_history: valid,
            pad0: 0.0,
        };
        self.write_cb(self.cb_motion, &cb);
        unsafe {
            let om_set_rt: unsafe extern "system" fn(ComPtr, u32, *const ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 33));
            let rs_set_vp: unsafe extern "system" fn(ComPtr, u32, *const D3D11Viewport) =
                std::mem::transmute(vtbl(self.ctx, 44));
            let rs_set_scissor: unsafe extern "system" fn(ComPtr, u32, *const D3D11Rect) =
                std::mem::transmute(vtbl(self.ctx, 45));
            let ia_set_il: unsafe extern "system" fn(ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 17));
            let ia_set_topo: unsafe extern "system" fn(ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 24));
            let vs_set: unsafe extern "system" fn(ComPtr, ComPtr, *const ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 11));
            let ps_set: unsafe extern "system" fn(ComPtr, ComPtr, *const ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 9));
            let ps_set_cb: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 16));
            let ps_set_srv: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 8));
            let ps_set_samp: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 10));
            let om_set_blend: unsafe extern "system" fn(ComPtr, ComPtr, *const f32, u32) =
                std::mem::transmute(vtbl(self.ctx, 35));
            let om_set_depth: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 36));
            let draw: unsafe extern "system" fn(ComPtr, u32, u32) =
                std::mem::transmute(vtbl(self.ctx, 13));

            let vp = D3D11Viewport {
                top_left_x: 0.0,
                top_left_y: 0.0,
                width: self.internal_w as f32,
                height: self.internal_h as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            let sc = D3D11Rect {
                left: 0,
                top: 0,
                right: self.internal_w as i32,
                bottom: self.internal_h as i32,
            };
            let bf = [1.0f32; 4];
            om_set_rt(self.ctx, 1, &self.motion_rtv, null_mut());
            rs_set_vp(self.ctx, 1, &vp);
            rs_set_scissor(self.ctx, 1, &sc);
            om_set_depth(self.ctx, self.depth_off, 0);
            om_set_blend(self.ctx, self.blend_opaque, bf.as_ptr(), 0xFFFF_FFFF);
            ia_set_il(self.ctx, null_mut());
            ia_set_topo(self.ctx, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            vs_set(self.ctx, self.vs_fs, null(), 0);
            ps_set(self.ctx, self.ps_motion, null(), 0);
            ps_set_cb(self.ctx, 0, 1, &self.cb_motion);
            ps_set_srv(self.ctx, 0, 1, &self.depth_srv);
            ps_set_samp(self.ctx, 0, 1, &self.samp_point);
            draw(self.ctx, 3, 0);
            let null_srv: ComPtr = null_mut();
            ps_set_srv(self.ctx, 0, 1, &null_srv);
        }
    }

    fn run_upscale_and_overlay(
        &mut self,
        target_rtv: ComPtr,
        out_w: u32,
        out_h: u32,
        src_srv: ComPtr,
        src_w: u32,
        src_h: u32,
        cfg: &PresentConfig,
        overlay: Option<OverlayLayer<'_>>,
    ) -> Result<(), String> {
        let (vx, vy, vw, vh) = compute_viewport(out_w, out_h, cfg.aspect);
        unsafe {
            let om_set_rt: unsafe extern "system" fn(ComPtr, u32, *const ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 33));
            let clear_rtv: unsafe extern "system" fn(ComPtr, ComPtr, *const f32) =
                std::mem::transmute(vtbl(self.ctx, 50));
            let rs_set_state: unsafe extern "system" fn(ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 43));
            let rs_set_vp: unsafe extern "system" fn(ComPtr, u32, *const D3D11Viewport) =
                std::mem::transmute(vtbl(self.ctx, 44));
            let rs_set_scissor: unsafe extern "system" fn(ComPtr, u32, *const D3D11Rect) =
                std::mem::transmute(vtbl(self.ctx, 45));
            let ia_set_il: unsafe extern "system" fn(ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 17));
            let ia_set_topo: unsafe extern "system" fn(ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 24));
            let vs_set: unsafe extern "system" fn(ComPtr, ComPtr, *const ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 11));
            let ps_set: unsafe extern "system" fn(ComPtr, ComPtr, *const ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 9));
            let ps_set_cb: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 16));
            let ps_set_srv: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 8));
            let ps_set_samp: unsafe extern "system" fn(ComPtr, u32, u32, *const ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 10));
            let om_set_blend: unsafe extern "system" fn(ComPtr, ComPtr, *const f32, u32) =
                std::mem::transmute(vtbl(self.ctx, 35));
            let om_set_depth: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 36));
            let draw: unsafe extern "system" fn(ComPtr, u32, u32) =
                std::mem::transmute(vtbl(self.ctx, 13));

            om_set_rt(self.ctx, 1, &target_rtv, null_mut());
            let black = [0.0f32, 0.0, 0.0, 1.0];
            clear_rtv(self.ctx, target_rtv, black.as_ptr());

            let vp = D3D11Viewport {
                top_left_x: vx,
                top_left_y: vy,
                width: vw,
                height: vh,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            let scissor = D3D11Rect {
                left: 0,
                top: 0,
                right: out_w as i32,
                bottom: out_h as i32,
            };
            rs_set_state(self.ctx, self.rs_state);
            rs_set_vp(self.ctx, 1, &vp);
            rs_set_scissor(self.ctx, 1, &scissor);
            om_set_depth(self.ctx, self.depth_off, 0);
            let blend_factor = [1.0f32; 4];
            om_set_blend(self.ctx, self.blend_opaque, blend_factor.as_ptr(), 0xFFFF_FFFF);

            ia_set_il(self.ctx, null_mut());
            ia_set_topo(self.ctx, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            vs_set(self.ctx, self.vs_fs, null(), 0);
            ps_set(self.ctx, self.ps_upscale, null(), 0);

            let uv_scale_y = if cfg.aspect == crate::gpu::AspectMode::Ratio16x9 {
                let src_ratio = src_w.max(1) as f32 / src_h.max(1) as f32;
                let dst_ratio = vw.max(1.0) / vh.max(1.0);
                if dst_ratio > src_ratio {
                    (src_ratio / dst_ratio).clamp(0.1, 1.0)
                } else {
                    1.0
                }
            } else {
                1.0
            };
            let depth_for_fx = if cfg.cinematic_fx && self.msaa_samples == 1 && !self.depth_srv.is_null() {
                self.depth_srv
            } else {
                null_mut()
            };
            let up_flags = u32::from(cfg.fxaa)
                | (u32::from(cfg.cinematic_fx) << 1)
                | (u32::from(!depth_for_fx.is_null()) << 2);
            let cb = UpscaleCb {
                tex_w: src_w.max(1) as f32,
                tex_h: src_h.max(1) as f32,
                inv_w: 1.0 / src_w.max(1) as f32,
                inv_h: 1.0 / src_h.max(1) as f32,
                mode: cfg.upscaler as u32,
                sharpness: cfg.sharpness.clamp(0.0, 1.0),
                flags: up_flags,
                uv_scale_y,
            };
            self.write_cb(self.cb_upscale, &cb);
            ps_set_cb(self.ctx, 0, 1, &self.cb_upscale);
            let samps = [self.samp_linear, self.samp_point];
            ps_set_samp(self.ctx, 0, 2, samps.as_ptr());
            let srvs = [src_srv, depth_for_fx];
            ps_set_srv(self.ctx, 0, 2, srvs.as_ptr());
            draw(self.ctx, 3, 0);

            if let Some(ov) = overlay {
                if ov.width > 0 && ov.height > 0 && !ov.pixels.is_empty() {
                    let prev_tex = self.ov_tex;
                    Self::ensure_dynamic_tex(
                        self.device,
                        &mut self.ov_tex,
                        &mut self.ov_srv,
                        &mut self.ov_w,
                        &mut self.ov_h,
                        ov.width,
                        ov.height,
                    )?;
                    let mut ov_h: u64 = 0xcbf2_9ce4_8422_2325;
                    for &p in ov.pixels.iter().step_by(4) {
                        ov_h ^= p as u64;
                        ov_h = ov_h.wrapping_mul(0x0000_0100_0000_01b3);
                    }
                    ov_h ^= ((ov.width as u64) << 32) | ov.height as u64;
                    if self.ov_tex != prev_tex || ov_h != self.ov_hash {
                        Self::upload_argb_texture(self.ctx, self.ov_tex, ov.pixels, ov.width, ov.height, false);
                        self.ov_hash = ov_h;
                    }
                    let full_vp = D3D11Viewport {
                        top_left_x: 0.0,
                        top_left_y: 0.0,
                        width: out_w as f32,
                        height: out_h as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    };
                    rs_set_vp(self.ctx, 1, &full_vp);
                    om_set_blend(self.ctx, self.blend_overlay, blend_factor.as_ptr(), 0xFFFF_FFFF);
                    ps_set(self.ctx, self.ps_overlay, null(), 0);
                    ps_set_srv(self.ctx, 0, 1, &self.ov_srv);
                    draw(self.ctx, 3, 0);
                }
            }

            let null_srv: ComPtr = null_mut();
            ps_set_srv(self.ctx, 0, 1, &null_srv);
        }
        Ok(())
    }

    fn present_swapchain(&self, vsync: bool) -> Result<(), String> {
        if self.swapchain.is_null() {
            return Ok(());
        }
        let present: unsafe extern "system" fn(ComPtr, u32, u32) -> HResult =
            unsafe { std::mem::transmute(vtbl(self.swapchain, 8)) };
        let hr = unsafe { present(self.swapchain, u32::from(vsync), 0) };
        if hr < 0 {
            return Err(format!("SwapChain::Present failed: 0x{:08x}", hr as u32));
        }
        Ok(())
    }
}

impl GpuBackend for GpuRenderer {
    fn info(&self) -> &GpuInfo {
        &self.info
    }

    fn present_scene(
        &mut self,
        scene: &TaScene,
        cfg: &PresentConfig,
        overlay: Option<OverlayLayer<'_>>,
    ) -> Result<(), String> {
        self.sync_window_size()?;
        let iw = cfg.internal_w.max(scene.width);
        let ih = cfg.internal_h.max(scene.height);
        let prev_msaa = self.msaa_samples;
        let resized = iw != self.internal_w || ih != self.internal_h;
        self.ensure_internal_targets(iw, ih, cfg.msaa_samples)?;
        if scene.scene_id != self.last_scene_id || resized || self.msaa_samples != prev_msaa {
            self.render_3d_scene_to_internal(scene, cfg.aniso_16x)?;
            self.run_motion_pass();
            self.last_scene_id = scene.scene_id;
        }
        self.run_upscale_and_overlay(
            self.backbuffer_rtv,
            self.backbuffer_w,
            self.backbuffer_h,
            self.scene_srv,
            self.internal_w,
            self.internal_h,
            cfg,
            overlay,
        )?;
        self.present_swapchain(cfg.vsync)
    }

    fn present_framebuffer(
        &mut self,
        pixels: &[u32],
        src_w: u32,
        src_h: u32,
        cfg: &PresentConfig,
        overlay: Option<OverlayLayer<'_>>,
    ) -> Result<(), String> {
        if src_w == 0 || src_h == 0 || pixels.is_empty() {
            return Ok(());
        }
        self.sync_window_size()?;
        Self::ensure_dynamic_tex(
            self.device,
            &mut self.fb_tex,
            &mut self.fb_srv,
            &mut self.fb_w,
            &mut self.fb_h,
            src_w,
            src_h,
        )?;
        Self::upload_argb_texture(self.ctx, self.fb_tex, pixels, src_w, src_h, true);
        self.run_upscale_and_overlay(
            self.backbuffer_rtv,
            self.backbuffer_w,
            self.backbuffer_h,
            self.fb_srv,
            src_w,
            src_h,
            cfg,
            overlay,
        )?;
        self.present_swapchain(cfg.vsync)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dc::pvr2_ta::{GpuBatch, RenderStats};
    use crate::gpu::AspectMode;

    #[test]
    fn d3d11_gpu_compiles_shaders_renders_3d_scene_and_upscales_fsr() {
        let mut gpu = GpuRenderer::init_offscreen_for_test().expect("D3D11 init failed");
        assert!(!gpu.info().adapter_name.is_empty());

        // Render a red 3D triangle covering the center of a 640x480 scene at 2x (1280x960) internal res.
        let scene = TaScene {
            scene_id: 1,
            width: 640,
            height: 480,
            bg_color: [0.0, 0.0, 0.0, 1.0],
            bg_depth: 0.0,
            alpha_ref: 0.0,
            vertices: vec![
                GpuVertex { pos: [100.0, 100.0, 1.0], uv: [0.0, 0.0], base: [1.0, 0.0, 0.0, 1.0], off: [0.0; 4] },
                GpuVertex { pos: [540.0, 100.0, 1.0], uv: [1.0, 0.0], base: [1.0, 0.0, 0.0, 1.0], off: [0.0; 4] },
                GpuVertex { pos: [320.0, 420.0, 1.0], uv: [0.5, 1.0], base: [1.0, 0.0, 0.0, 1.0], off: [0.0; 4] },
            ],
            batches: vec![GpuBatch {
                start: 0,
                count: 3,
                list: 0,
                tex_key: None,
                pcw: 0x8080_0000,
                isp: 0xE000_0000, // depth ALWAYS
                tsp: 0,
                clip: None,
            }],
            textures: HashMap::new(),
            stats: RenderStats { polys: 1, tris: 1, ..Default::default() },
        };
        gpu.ensure_internal_targets(1280, 960, 1).unwrap();
        gpu.render_3d_scene_to_internal(&scene, true).unwrap();

        // Create an offscreen output texture + RTV + staging texture to read back FSR/RCAS output.
        unsafe {
            let create_tex: unsafe extern "system" fn(
                ComPtr,
                *const D3D11Texture2dDesc,
                *const D3D11SubresourceData,
                *mut ComPtr,
            ) -> HResult = std::mem::transmute(vtbl(gpu.device, 5));
            let create_rtv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(gpu.device, 9));
            let copy_res: unsafe extern "system" fn(ComPtr, ComPtr, ComPtr) =
                std::mem::transmute(vtbl(gpu.ctx, 47));
            let map: unsafe extern "system" fn(
                ComPtr,
                ComPtr,
                u32,
                u32,
                u32,
                *mut D3D11MappedSubresource,
            ) -> HResult = std::mem::transmute(vtbl(gpu.ctx, 14));
            let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(gpu.ctx, 15));

            let out_desc = D3D11Texture2dDesc {
                width: 640,
                height: 480,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_DEFAULT,
                bind_flags: D3D11_BIND_RENDER_TARGET,
                cpu_access_flags: 0,
                misc_flags: 0,
            };
            let mut out_tex = null_mut();
            let mut out_rtv = null_mut();
            assert!(create_tex(gpu.device, &out_desc, null(), &mut out_tex) >= 0);
            assert!(create_rtv(gpu.device, out_tex, null(), &mut out_rtv) >= 0);

            let cfg = PresentConfig {
                internal_w: 1280,
                internal_h: 960,
                upscaler: UpscalerMode::FsrRcas,
                sharpness: 0.7,
                aspect: AspectMode::Ratio4x3,
                vsync: false,
                aniso_16x: true,
                fxaa: false,
                msaa_samples: 4,
                cinematic_fx: false,
            };
            gpu.ensure_internal_targets(1280, 960, cfg.msaa_samples).unwrap();
            gpu.render_3d_scene_to_internal(&scene, cfg.aniso_16x).unwrap();
            gpu.run_upscale_and_overlay(out_rtv, 640, 480, gpu.scene_srv, 1280, 960, &cfg, None)
                .unwrap();
            // Smoke-test the v0.2.7/v0.2.8 upscalers, FXAA, cinematic post-FX, and 16:9 crop on the real D3D11 device.
            for (upscaler, fxaa, cinematic_fx, aspect) in [
                (UpscalerMode::Lanczos3, false, false, AspectMode::Ratio4x3),
                (UpscalerMode::CrtScanline, false, false, AspectMode::Ratio4x3),
                (UpscalerMode::Xbrz, false, false, AspectMode::Ratio4x3),
                (UpscalerMode::FsrRcas, true, true, AspectMode::Ratio16x9),
            ] {
                let test_cfg = PresentConfig { upscaler, fxaa, cinematic_fx, aspect, ..cfg };
                gpu.run_upscale_and_overlay(out_rtv, 640, 480, gpu.scene_srv, 1280, 960, &test_cfg, None)
                    .unwrap();
            }
            gpu.run_upscale_and_overlay(out_rtv, 640, 480, gpu.scene_srv, 1280, 960, &cfg, None)
                .unwrap();

            let stage_desc = D3D11Texture2dDesc {
                usage: D3D11_USAGE_STAGING,
                bind_flags: 0,
                cpu_access_flags: D3D11_CPU_ACCESS_READ,
                ..out_desc
            };
            let mut stage = null_mut();
            assert!(create_tex(gpu.device, &stage_desc, null(), &mut stage) >= 0);
            copy_res(gpu.ctx, stage, out_tex);

            let mut mapped = D3D11MappedSubresource { data: null_mut(), row_pitch: 0, depth_pitch: 0 };
            assert!(map(gpu.ctx, stage, 0, D3D11_MAP_READ, 0, &mut mapped) >= 0);
            let center = (mapped.data as *const u8).add(240 * mapped.row_pitch as usize + 320 * 4);
            let rgba = [*center, *center.add(1), *center.add(2), *center.add(3)];
            let corner = mapped.data as *const u8;
            let bg = [*corner, *corner.add(1), *corner.add(2), *corner.add(3)];
            unmap(gpu.ctx, stage, 0);
            com_release(stage);
            com_release(out_rtv);
            com_release(out_tex);

            assert!(rgba[0] > 240 && rgba[1] < 15 && rgba[2] < 15, "expected red center pixel, got {rgba:?}");
            assert!(bg[0] < 10 && bg[1] < 10 && bg[2] < 10, "expected black corner pixel, got {bg:?}");
        }
    }

    #[test]
    fn d3d11_gpu_updates_cached_texture_when_vram_pixels_change() {
        use crate::dc::pvr2_ta::GpuTexture;

        let mut gpu = GpuRenderer::init_offscreen_for_test().expect("D3D11 init failed");
        gpu.ensure_internal_targets(640, 480, 1).unwrap();

        let make_scene = |scene_id: u64, rgba_pixel: [u8; 4]| -> TaScene {
            let mut rgba = Vec::with_capacity(8 * 8 * 4);
            for _ in 0..64 {
                rgba.extend_from_slice(&rgba_pixel);
            }
            let mut textures = HashMap::new();
            textures.insert(
                0x1E0C_5B00_0000_003Eu64,
                std::sync::Arc::new(GpuTexture { width: 8, height: 8, rgba, is_yuv: false, content_gen: 0 }),
            );
            TaScene {
                scene_id,
                width: 640,
                height: 480,
                bg_color: [0.0, 0.0, 0.0, 1.0],
                bg_depth: 0.0,
                alpha_ref: 0.0,
                vertices: vec![
                    GpuVertex { pos: [0.0, 0.0, 1.0], uv: [0.0, 0.0], base: [1.0; 4], off: [0.0; 4] },
                    GpuVertex { pos: [640.0, 0.0, 1.0], uv: [1.0, 0.0], base: [1.0; 4], off: [0.0; 4] },
                    GpuVertex { pos: [0.0, 480.0, 1.0], uv: [0.0, 1.0], base: [1.0; 4], off: [0.0; 4] },
                    GpuVertex { pos: [640.0, 0.0, 1.0], uv: [1.0, 0.0], base: [1.0; 4], off: [0.0; 4] },
                    GpuVertex { pos: [640.0, 480.0, 1.0], uv: [1.0, 1.0], base: [1.0; 4], off: [0.0; 4] },
                    GpuVertex { pos: [0.0, 480.0, 1.0], uv: [0.0, 1.0], base: [1.0; 4], off: [0.0; 4] },
                ],
                batches: vec![GpuBatch {
                    start: 0,
                    count: 6,
                    list: 0,
                    tex_key: Some(0x1E0C_5B00_0000_003Eu64),
                    pcw: 0x8080_0008,
                    isp: 0xE000_0000,
                    tsp: 0, // decal
                    clip: None,
                }],
                textures,
                stats: RenderStats { polys: 1, tris: 2, textures: 1, ..Default::default() },
            }
        };

        let read_center = |gpu: &GpuRenderer| -> [u8; 4] {
            unsafe {
                let create_tex: unsafe extern "system" fn(
                    ComPtr,
                    *const D3D11Texture2dDesc,
                    *const D3D11SubresourceData,
                    *mut ComPtr,
                ) -> HResult = std::mem::transmute(vtbl(gpu.device, 5));
                let copy_res: unsafe extern "system" fn(ComPtr, ComPtr, ComPtr) =
                    std::mem::transmute(vtbl(gpu.ctx, 47));
                let map: unsafe extern "system" fn(
                    ComPtr,
                    ComPtr,
                    u32,
                    u32,
                    u32,
                    *mut D3D11MappedSubresource,
                ) -> HResult = std::mem::transmute(vtbl(gpu.ctx, 14));
                let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                    std::mem::transmute(vtbl(gpu.ctx, 15));

                let stage_desc = D3D11Texture2dDesc {
                    width: 640,
                    height: 480,
                    mip_levels: 1,
                    array_size: 1,
                    format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                    usage: D3D11_USAGE_STAGING,
                    bind_flags: 0,
                    cpu_access_flags: D3D11_CPU_ACCESS_READ,
                    misc_flags: 0,
                };
                let mut stage = null_mut();
                assert!(create_tex(gpu.device, &stage_desc, null(), &mut stage) >= 0);
                copy_res(gpu.ctx, stage, gpu.scene_tex);
                let mut mapped = D3D11MappedSubresource { data: null_mut(), row_pitch: 0, depth_pitch: 0 };
                assert!(map(gpu.ctx, stage, 0, D3D11_MAP_READ, 0, &mut mapped) >= 0);
                let p = (mapped.data as *const u8).add(240 * mapped.row_pitch as usize + 320 * 4);
                let out = [*p, *p.add(1), *p.add(2), *p.add(3)];
                unmap(gpu.ctx, stage, 0);
                com_release(stage);
                out
            }
        };

        // Frame 1: solid red at key 0x1E0C_5B00_0000_003E
        let scene1 = make_scene(1, [255, 0, 0, 255]);
        gpu.render_3d_scene_to_internal(&scene1, true).unwrap();
        let c1 = read_center(&gpu);
        assert!(c1[0] > 240 && c1[1] < 15 && c1[2] < 15, "frame 1 expected red, got {c1:?}");

        // Frame 2: guest overwrites VRAM at the SAME tex_key with solid blue (Sofdec FMV / dynamic UI).
        let scene2 = make_scene(2, [0, 0, 255, 255]);
        gpu.render_3d_scene_to_internal(&scene2, true).unwrap();
        let c2 = read_center(&gpu);
        assert!(c2[0] < 15 && c2[1] < 15 && c2[2] > 240, "frame 2 expected updated blue, got {c2:?}");
    }

    #[test]
    fn d3d11_gpu_decodes_yuv422_texture_on_shader() {
        use crate::dc::pvr2_ta::GpuTexture;

        let mut gpu = GpuRenderer::init_offscreen_for_test().expect("D3D11 init failed");
        gpu.ensure_internal_targets(640, 480, 1).unwrap();

        // Pack raw YUV422 [Y=128, U=84, V=255] -> expected BT.601 RGB:
        // R = 128 + 1.375*(127) = 255 (clamped)
        // G = 128 - 0.34375*(-44) - 0.6875*(127) = ~56
        // B = 128 + 1.71875*(-44) = ~52
        let mut rgba = Vec::with_capacity(8 * 8 * 4);
        for _ in 0..64 {
            rgba.extend_from_slice(&[128, 84, 255, 255]);
        }
        let mut textures = HashMap::new();
        textures.insert(
            0x2222_0000_0000_0001u64,
            std::sync::Arc::new(GpuTexture { width: 8, height: 8, rgba, is_yuv: true, content_gen: 1 }),
        );
        let scene = TaScene {
            scene_id: 10,
            width: 640,
            height: 480,
            bg_color: [0.0, 0.0, 0.0, 1.0],
            bg_depth: 0.0,
            alpha_ref: 0.0,
            vertices: vec![
                GpuVertex { pos: [0.0, 0.0, 1.0], uv: [0.0, 0.0], base: [1.0; 4], off: [0.0; 4] },
                GpuVertex { pos: [640.0, 0.0, 1.0], uv: [1.0, 0.0], base: [1.0; 4], off: [0.0; 4] },
                GpuVertex { pos: [0.0, 480.0, 1.0], uv: [0.0, 1.0], base: [1.0; 4], off: [0.0; 4] },
                GpuVertex { pos: [640.0, 0.0, 1.0], uv: [1.0, 0.0], base: [1.0; 4], off: [0.0; 4] },
                GpuVertex { pos: [640.0, 480.0, 1.0], uv: [1.0, 1.0], base: [1.0; 4], off: [0.0; 4] },
                GpuVertex { pos: [0.0, 480.0, 1.0], uv: [0.0, 1.0], base: [1.0; 4], off: [0.0; 4] },
            ],
            batches: vec![GpuBatch {
                start: 0,
                count: 6,
                list: 0,
                tex_key: Some(0x2222_0000_0000_0001u64),
                pcw: 0x08,
                isp: 7 << 29,
                tsp: 0,
                clip: None,
            }],
            textures,
            stats: RenderStats::default(),
        };
        gpu.render_3d_scene_to_internal(&scene, true).unwrap();

        let rgba_out = unsafe {
            let create_tex: unsafe extern "system" fn(
                ComPtr,
                *const D3D11Texture2dDesc,
                *const D3D11SubresourceData,
                *mut ComPtr,
            ) -> HResult = std::mem::transmute(vtbl(gpu.device, 5));
            let copy_res: unsafe extern "system" fn(ComPtr, ComPtr, ComPtr) =
                std::mem::transmute(vtbl(gpu.ctx, 47));
            let map: unsafe extern "system" fn(
                ComPtr,
                ComPtr,
                u32,
                u32,
                u32,
                *mut D3D11MappedSubresource,
            ) -> HResult = std::mem::transmute(vtbl(gpu.ctx, 14));
            let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(gpu.ctx, 15));
            let stage_desc = D3D11Texture2dDesc {
                width: 640,
                height: 480,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_STAGING,
                bind_flags: 0,
                cpu_access_flags: D3D11_CPU_ACCESS_READ,
                misc_flags: 0,
            };
            let mut stage = null_mut();
            assert!(create_tex(gpu.device, &stage_desc, null(), &mut stage) >= 0);
            copy_res(gpu.ctx, stage, gpu.scene_tex);
            let mut mapped = D3D11MappedSubresource { data: null_mut(), row_pitch: 0, depth_pitch: 0 };
            assert!(map(gpu.ctx, stage, 0, D3D11_MAP_READ, 0, &mut mapped) >= 0);
            let p = (mapped.data as *const u8).add(240 * mapped.row_pitch as usize + 320 * 4);
            let out = [*p, *p.add(1), *p.add(2), *p.add(3)];
            unmap(gpu.ctx, stage, 0);
            com_release(stage);
            out
        };
        assert!(rgba_out[0] > 245, "expected R~255 from YUV422 GPU decode, got {rgba_out:?}");
        assert!((48..=64).contains(&rgba_out[1]), "expected G~56 from YUV422 GPU decode, got {rgba_out:?}");
        assert!((44..=60).contains(&rgba_out[2]), "expected B~52 from YUV422 GPU decode, got {rgba_out:?}");
    }

    #[test]
    fn d3d11_motion_reprojection_shader_compiles() {
        let compiler = unsafe { LoadLibraryW(wide("d3dcompiler_47.dll").as_ptr()) };
        assert!(!compiler.is_null(), "d3dcompiler_47.dll missing");
        let compile_fn: FnD3DCompile = unsafe {
            let p = GetProcAddress(compiler, c"D3DCompile".as_ptr());
            assert!(!p.is_null(), "D3DCompile missing");
            std::mem::transmute(p)
        };
        let blob = compile_shader(
            compile_fn,
            crate::gpu::motion::HLSL_MOTION_REPROJECTION,
            c"ps_motion",
            c"ps_5_0",
        )
        .expect("HLSL_MOTION_REPROJECTION must compile cleanly");
        unsafe { com_release(blob) };
    }

    #[test]
    fn d3d11_motion_vector_rt_produces_exact_uv_shift() {
        let mut gpu = GpuRenderer::init_offscreen_for_test().expect("D3D11 init failed");
        gpu.ensure_internal_targets(640, 480, 1).unwrap();
        assert!(!gpu.motion_tex.is_null(), "R16G16_FLOAT motion_tex must be allocated");
        assert!(!gpu.motion_rtv.is_null(), "motion_rtv must be allocated");
        assert!(!gpu.depth_srv.is_null(), "R32_FLOAT depth_srv must be allocated");

        // Frame 1 at origin, Frame 2 shifted +0.2 in NDC (+0.1 in UV).
        let mut m2 = crate::gpu::motion::IDENTITY;
        m2[12] = 0.2;
        gpu.update_camera_matrix(Some(crate::gpu::motion::IDENTITY));
        gpu.update_camera_matrix(Some(m2));
        gpu.run_motion_pass();

        let (du, dv) = unsafe {
            let create_tex: unsafe extern "system" fn(
                ComPtr,
                *const D3D11Texture2dDesc,
                *const D3D11SubresourceData,
                *mut ComPtr,
            ) -> HResult = std::mem::transmute(vtbl(gpu.device, 5));
            let copy_res: unsafe extern "system" fn(ComPtr, ComPtr, ComPtr) =
                std::mem::transmute(vtbl(gpu.ctx, 47));
            let map: unsafe extern "system" fn(
                ComPtr,
                ComPtr,
                u32,
                u32,
                u32,
                *mut D3D11MappedSubresource,
            ) -> HResult = std::mem::transmute(vtbl(gpu.ctx, 14));
            let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(gpu.ctx, 15));
            let stage_desc = D3D11Texture2dDesc {
                width: 640,
                height: 480,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_R16G16_FLOAT,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_STAGING,
                bind_flags: 0,
                cpu_access_flags: D3D11_CPU_ACCESS_READ,
                misc_flags: 0,
            };
            let mut stage = null_mut();
            assert!(create_tex(gpu.device, &stage_desc, null(), &mut stage) >= 0);
            copy_res(gpu.ctx, stage, gpu.motion_tex);
            let mut mapped = D3D11MappedSubresource { data: null_mut(), row_pitch: 0, depth_pitch: 0 };
            assert!(map(gpu.ctx, stage, 0, D3D11_MAP_READ, 0, &mut mapped) >= 0);
            let p = (mapped.data as *const u8).add(240 * mapped.row_pitch as usize + 320 * 4) as *const u16;
            let raw_u = *p;
            let raw_v = *p.add(1);
            unmap(gpu.ctx, stage, 0);
            com_release(stage);
            (f16_to_f32(raw_u), f16_to_f32(raw_v))
        };
        // At z_ndc = 0.0 (near plane), perspective_4x3() amplifies the +0.2 view shift to du ~= -0.288.
        assert!((du - (-0.288)).abs() < 0.01, "expected perspective RG16F du~-0.288, got ({du}, {dv})");
        assert!(dv.abs() < 0.01, "expected RG16F dv~0.0, got ({du}, {dv})");
    }

    fn f16_to_f32(h: u16) -> f32 {
        let sign = ((h >> 15) & 1) as u32;
        let exp = ((h >> 10) & 0x1F) as i32;
        let mant = (h & 0x3FF) as u32;
        if exp == 0 {
            if mant == 0 {
                return f32::from_bits(sign << 31);
            }
            let val = (mant as f32) * (1.0 / 16_777_216.0);
            return if sign != 0 { -val } else { val };
        }
        let bits = (sign << 31) | (((exp - 15 + 127) as u32) << 23) | (mant << 13);
        f32::from_bits(bits)
    }
}
