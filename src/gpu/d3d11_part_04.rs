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

}
