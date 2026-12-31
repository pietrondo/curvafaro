impl GpuRenderer {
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

