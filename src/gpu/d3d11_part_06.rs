impl GpuRenderer {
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

}
