#[cfg(test)]
mod tests {
    use super::*;
    use crate::dc::pvr2_ta::RenderStats;

    #[test]
    fn glx_renderer_draws_framebuffer_and_scene_when_x11_is_available() {
        let Some(x11) = (unsafe { X11::load() }) else {
            return;
        };
        unsafe {
            let display = (x11.open_display)(std::ptr::null());
            if display.is_null() {
                return;
            }
            let screen = (x11.default_screen)(display);
            let root = (x11.root_window)(display, screen);
            let xid = (x11.create_simple_window)(display, root, 0, 0, 160, 120, 0, 0, 0);
            if xid == 0 {
                (x11.close_display)(display);
                return;
            }
            (x11.map_window)(display, xid);
            let Some(mut gpu) = GpuRenderer::for_x11(display, xid as u64, 160, 120).ok() else {
                (x11.destroy_window)(display, xid);
                (x11.close_display)(display);
                return;
            };
            run_glx_render_test(&mut gpu);
            drop(gpu);
            (x11.destroy_window)(display, xid);
            (x11.close_display)(display);
        }
    }

    fn run_glx_render_test(gpu: &mut GpuRenderer) {
        let cfg = PresentConfig {
            internal_w: 640,
            internal_h: 480,
            upscaler: crate::gpu::UpscalerMode::Nearest,
            sharpness: 0.6,
            aspect: AspectMode::Stretch,
            vsync: false,
            aniso_16x: false,
            fxaa: true,
            msaa_samples: 1,
            cinematic_fx: true,
        };
        let pixels = vec![0x00FF_0000u32; 160 * 120];
        gpu.draw_framebuffer(&pixels, 160, 120, &cfg, None).unwrap();
        unsafe {
            let mut out = [0u8; 4];
            (gpu.gl.glReadPixels)(80, 60, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
            assert!(out[0] > 200 && out[1] < 50 && out[2] < 50, "expected red center, got {out:?}");
            assert_eq!((gpu.gl.glGetError)(), 0);
        }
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
            batches: vec![crate::dc::pvr2_ta::GpuBatch {
                start: 0,
                count: 3,
                list: 0,
                tex_key: None,
                pcw: 0x8080_0000,
                isp: 0xE000_0000,
                tsp: 0,
                clip: None,
            }],
            textures: HashMap::new(),
            stats: RenderStats { polys: 1, tris: 1, ..Default::default() },
        };
        let scene_cfg = PresentConfig { fxaa: false, cinematic_fx: false, ..cfg };
        gpu.draw_scene(&scene, &scene_cfg, None).unwrap();
        unsafe {
            let mut out = [0u8; 4];
            (gpu.gl.glReadPixels)(80, 60, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
            assert!(out[0] > 200 && out[1] < 50 && out[2] < 50, "expected red scene center, got {out:?}");
            assert_eq!((gpu.gl.glGetError)(), 0);
        }
        gpu.present_scene(&scene, &cfg, None).unwrap();
        unsafe { assert_eq!((gpu.gl.glGetError)(), 0) };
    }
}
