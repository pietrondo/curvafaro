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

