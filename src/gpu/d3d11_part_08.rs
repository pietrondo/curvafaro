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
