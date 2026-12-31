fn pvr2_blend_gl(code: u32) -> u32 {
    match code & 7 {
        0 => GL_ZERO,
        1 => GL_ONE,
        2 => GL_DST_COLOR,
        3 => GL_ONE_MINUS_DST_COLOR,
        4 => GL_SRC_ALPHA,
        5 => GL_ONE_MINUS_SRC_ALPHA,
        6 => GL_DST_ALPHA,
        _ => GL_ONE_MINUS_DST_ALPHA,
    }
}

fn pvr2_depth_gl(isp: u32) -> u32 {
    match (isp >> 29) & 7 {
        0 => GL_NEVER,
        1 => GL_LESS,
        2 => GL_EQUAL,
        3 => GL_LEQUAL,
        4 => GL_GREATER,
        5 => GL_NOTEQUAL,
        6 => GL_GEQUAL,
        _ => GL_ALWAYS,
    }
}

unsafe fn ensure_dyn_texture(
    gl: &Gl,
    tex: &mut u32,
    cur_w: &mut u32,
    cur_h: &mut u32,
    w: u32,
    h: u32,
) -> Result<(), String> {
    if w == 0 || h == 0 {
        return Err("zero-sized texture".to_owned());
    }
    if *tex != 0 && *cur_w == w && *cur_h == h {
        return Ok(());
    }
    if *tex == 0 {
        (gl.glGenTextures)(1, tex);
    }
    (gl.glBindTexture)(GL_TEXTURE_2D, *tex);
    (gl.glTexImage2D)(
        GL_TEXTURE_2D,
        0,
        GL_RGBA8,
        w as c_int,
        h as c_int,
        0,
        GL_BGRA,
        GL_UNSIGNED_BYTE,
        std::ptr::null(),
    );
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    *cur_w = w;
    *cur_h = h;
    Ok(())
}

impl GpuRenderer {
    fn render_3d_scene_to_internal(&mut self, scene: &TaScene, _aniso_16x: bool) -> Result<(), String> {
        self.upload_scene_textures(scene);
        let iw = self.internal_w;
        let ih = self.internal_h;
        unsafe {
            let gl = &self.gl;
            let target_fbo = if self.msaa_samples > 1 && self.msaa_fbo != 0 {
                self.msaa_fbo
            } else {
                self.scene_fbo
            };
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, target_fbo);
            (gl.glViewport)(0, 0, iw as c_int, ih as c_int);
            (gl.glScissor)(0, 0, iw as c_int, ih as c_int);
            (gl.glEnable)(GL_SCISSOR_TEST);
            (gl.glColorMask)(1, 1, 1, 1);
            (gl.glDepthMask)(1);
            (gl.glEnable)(GL_DEPTH_TEST);
            (gl.glDisable)(GL_BLEND);
            (gl.glDisable)(GL_CULL_FACE);
            (gl.glClearColor)(
                scene.bg_color[0],
                scene.bg_color[1],
                scene.bg_color[2],
                scene.bg_color[3],
            );
            let clear_z = (scene.bg_depth.max(0.0) / (1.0 + scene.bg_depth.max(0.0))).clamp(0.0, 1.0);
            (gl.glClearDepth)(clear_z as f64);
            (gl.glClear)(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);

            if !scene.vertices.is_empty() && !scene.batches.is_empty() {
                (gl.glUseProgram)(self.prog_pvr2);
                (gl.glUniform1f)(self.u_pvr.screen_w, scene.width.max(1) as f32);
                (gl.glUniform1f)(self.u_pvr.screen_h, scene.height.max(1) as f32);
                (gl.glUniform1f)(self.u_pvr.alpha_ref, scene.alpha_ref);
                (gl.glUniform1i)(self.u_pvr.tex0, 0);
                (gl.glBindSampler)(0, 0);
                (gl.glActiveTexture)(GL_TEXTURE0);
                (gl.glBindVertexArray)(self.vao_scene);
                (gl.glBindBuffer)(GL_ARRAY_BUFFER, self.vbo);
                let bytes = scene.vertices.len() * std::mem::size_of::<GpuVertex>();
                (gl.glBufferData)(
                    GL_ARRAY_BUFFER,
                    bytes as isize,
                    scene.vertices.as_ptr() as *const c_void,
                    GL_DYNAMIC_DRAW,
                );
                self.vbo_verts = scene.vertices.len();
                let stride = std::mem::size_of::<GpuVertex>() as c_int;
                (gl.glVertexAttribPointer)(0, 3, 0x1406, 0, stride, std::ptr::null());
                (gl.glVertexAttribPointer)(1, 2, 0x1406, 0, stride, 12 as *const c_void);
                (gl.glVertexAttribPointer)(2, 4, 0x1406, 0, stride, 20 as *const c_void);
                (gl.glVertexAttribPointer)(3, 4, 0x1406, 0, stride, 36 as *const c_void);
                for i in 0..4u32 {
                    (gl.glEnableVertexAttribArray)(i);
                }
                let sx = iw as f32 / scene.width.max(1) as f32;
                let sy = ih as f32 / scene.height.max(1) as f32;
                for batch in &scene.batches {
                    if batch.count == 0 {
                        continue;
                    }
                    let (left, top, right, bottom) = match batch.clip {
                        Some([x0, y0, x1, y1]) => (
                            ((x0 as f32 * sx).floor() as c_int).clamp(0, iw as c_int),
                            ((y0 as f32 * sy).floor() as c_int).clamp(0, ih as c_int),
                            (((x1 + 1) as f32 * sx).ceil() as c_int).clamp(0, iw as c_int),
                            (((y1 + 1) as f32 * sy).ceil() as c_int).clamp(0, ih as c_int),
                        ),
                        None => (0, 0, iw as c_int, ih as c_int),
                    };
                    (gl.glScissor)(left, ih as c_int - bottom, (right - left).max(0), (bottom - top).max(0));

                    let zwrite = (batch.isp & (1 << 26)) == 0;
                    (gl.glDepthFunc)(pvr2_depth_gl(batch.isp));
                    (gl.glDepthMask)(u8::from(zwrite));
                    if batch.list == 2 {
                        (gl.glEnable)(GL_BLEND);
                        (gl.glBlendFunc)(
                            pvr2_blend_gl((batch.tsp >> 29) & 7),
                            pvr2_blend_gl((batch.tsp >> 26) & 7),
                        );
                        (gl.glBlendEquation)(GL_FUNC_ADD);
                    } else {
                        (gl.glDisable)(GL_BLEND);
                    }

                    let (tex_id, tex_is_yuv) = batch
                        .tex_key
                        .and_then(|k| self.tex_cache.get(&k).map(|t| (t.tex, t.is_yuv)))
                        .unwrap_or((self.dummy_tex, false));
                    (gl.glBindTexture)(GL_TEXTURE_2D, tex_id);
                    let filter = (batch.tsp >> 13) & 3;
                    let gl_filter = if filter == 0 { GL_NEAREST } else { GL_LINEAR };
                    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, gl_filter);
                    (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, gl_filter);

                    let mut flags = 0u32;
                    if batch.tex_key.is_some_and(|k| self.tex_cache.contains_key(&k)) {
                        flags |= 1;
                    }
                    flags |= ((batch.tsp >> 6) & 3) << 1;
                    if (batch.tsp & (1 << 19)) != 0 {
                        flags |= 1 << 3;
                    }
                    if batch.list == 4 {
                        flags |= 1 << 4;
                    }
                    if (batch.pcw & 4) != 0 {
                        flags |= 1 << 5;
                    }
                    if (batch.tsp & (1 << 18)) != 0 {
                        flags |= 1 << 6;
                    }
                    if (batch.tsp & (1 << 17)) != 0 {
                        flags |= 1 << 7;
                    }
                    if (batch.tsp & (1 << 16)) != 0 {
                        flags |= 1 << 8;
                    }
                    if (batch.tsp & (1 << 15)) != 0 {
                        flags |= 1 << 9;
                    }
                    if tex_is_yuv {
                        flags |= 1 << 10;
                    }
                    (gl.glUniform1ui)(self.u_pvr.flags, flags);
                    (gl.glDrawArrays)(GL_TRIANGLES, batch.start as c_int, batch.count as c_int);
                }
                (gl.glBindVertexArray)(0);
            }
            if self.msaa_samples > 1 && self.msaa_fbo != 0 {
                (gl.glBindFramebuffer)(GL_READ_FRAMEBUFFER, self.msaa_fbo);
                (gl.glBindFramebuffer)(GL_DRAW_FRAMEBUFFER, self.scene_fbo);
                (gl.glBlitFramebuffer)(
                    0,
                    0,
                    iw as c_int,
                    ih as c_int,
                    0,
                    0,
                    iw as c_int,
                    ih as c_int,
                    GL_COLOR_BUFFER_BIT,
                    0x2600,
                );
            }
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
        }
        Ok(())
    }

    fn run_upscale_and_overlay(
        &mut self,
        src_tex: u32,
        src_w: u32,
        src_h: u32,
        cfg: &PresentConfig,
        overlay: Option<OverlayLayer<'_>>,
        depth_valid: bool,
        out_w: u32,
        out_h: u32,
    ) -> Result<(), String> {
        let out_w = out_w.max(1);
        let out_h = out_h.max(1);
        let (vx, vy, vw, vh) = compute_viewport(out_w, out_h, cfg.aspect);
        unsafe {
            let gl = &self.gl;
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
            (gl.glDisable)(GL_DEPTH_TEST);
            (gl.glDisable)(GL_SCISSOR_TEST);
            (gl.glDisable)(GL_BLEND);
            (gl.glColorMask)(1, 1, 1, 1);
            (gl.glViewport)(0, 0, out_w as c_int, out_h as c_int);
            (gl.glClearColor)(0.0, 0.0, 0.0, 1.0);
            (gl.glClear)(GL_COLOR_BUFFER_BIT);
            let gl_vx = vx.round() as c_int;
            let gl_vy = (out_h as f32 - vy - vh).round() as c_int;
            let gl_vw = vw.round() as c_int;
            let gl_vh = vh.round() as c_int;
            (gl.glViewport)(gl_vx, gl_vy, gl_vw.max(1), gl_vh.max(1));
            (gl.glUseProgram)(self.prog_up);
            (gl.glBindVertexArray)(self.vao_fs);
            (gl.glActiveTexture)(GL_TEXTURE0);
            (gl.glBindTexture)(GL_TEXTURE_2D, src_tex);
            (gl.glBindSampler)(0, self.samp_linear);
            (gl.glActiveTexture)(GL_TEXTURE1);
            (gl.glBindTexture)(
                GL_TEXTURE_2D,
                if depth_valid { self.depth_tex } else { self.dummy_tex },
            );
            (gl.glBindSampler)(1, self.samp_point);
            (gl.glActiveTexture)(GL_TEXTURE0);
            let uv_scale_y = if cfg.aspect == AspectMode::Ratio16x9 {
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
            let up_flags = u32::from(cfg.fxaa)
                | (u32::from(cfg.cinematic_fx) << 1)
                | (u32::from(depth_valid) << 2);
            (gl.glUniform1i)(self.u_up.src_tex, 0);
            (gl.glUniform1i)(self.u_up.depth_tex, 1);
            (gl.glUniform1f)(self.u_up.tex_w, src_w.max(1) as f32);
            (gl.glUniform1f)(self.u_up.tex_h, src_h.max(1) as f32);
            (gl.glUniform1f)(self.u_up.inv_w, 1.0 / src_w.max(1) as f32);
            (gl.glUniform1f)(self.u_up.inv_h, 1.0 / src_h.max(1) as f32);
            (gl.glUniform1i)(self.u_up.mode, cfg.upscaler as c_int);
            (gl.glUniform1f)(self.u_up.sharpness, cfg.sharpness.clamp(0.0, 1.0));
            (gl.glUniform1ui)(self.u_up.flags, up_flags);
            (gl.glUniform1f)(self.u_up.uv_scale_y, uv_scale_y);
            (gl.glDrawArrays)(GL_TRIANGLES, 0, 3);

            if let Some(ov) = overlay {
                if ov.width > 0
                    && ov.height > 0
                    && ov.pixels.len() >= (ov.width as usize) * (ov.height as usize)
                {
                    let prev = self.ov_tex;
                    ensure_dyn_texture(
                        gl,
                        &mut self.ov_tex,
                        &mut self.ov_w,
                        &mut self.ov_h,
                        ov.width,
                        ov.height,
                    )?;
                    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                    for &p in ov.pixels.iter().step_by(4) {
                        h ^= p as u64;
                        h = h.wrapping_mul(0x0000_0100_0000_01b3);
                    }
                    h ^= ((ov.width as u64) << 32) | ov.height as u64;
                    if self.ov_tex != prev || h != self.ov_hash {
                        (gl.glBindTexture)(GL_TEXTURE_2D, self.ov_tex);
                        (gl.glTexSubImage2D)(
                            GL_TEXTURE_2D,
                            0,
                            0,
                            0,
                            ov.width as c_int,
                            ov.height as c_int,
                            GL_BGRA,
                            GL_UNSIGNED_BYTE,
                            ov.pixels.as_ptr() as *const c_void,
                        );
                        self.ov_hash = h;
                    }
                    (gl.glViewport)(0, 0, out_w as c_int, out_h as c_int);
                    (gl.glUseProgram)(self.prog_overlay);
                    (gl.glBindVertexArray)(self.vao_fs);
                    (gl.glActiveTexture)(GL_TEXTURE0);
                    (gl.glBindTexture)(GL_TEXTURE_2D, self.ov_tex);
                    (gl.glBindSampler)(0, self.samp_linear);
                    (gl.glUniform1i)(self.u_ov_tex0, 0);
                    (gl.glEnable)(GL_BLEND);
                    (gl.glBlendFunc)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
                    (gl.glBlendEquation)(GL_FUNC_ADD);
                    (gl.glDrawArrays)(GL_TRIANGLES, 0, 3);
                    (gl.glDisable)(GL_BLEND);
                }
            }
            (gl.glBindSampler)(0, 0);
            (gl.glBindSampler)(1, 0);
            (gl.glActiveTexture)(GL_TEXTURE0);
            (gl.glBindVertexArray)(0);
        }
        Ok(())
    }

    fn draw_framebuffer(
        &mut self,
        pixels: &[u32],
        src_w: u32,
        src_h: u32,
        cfg: &PresentConfig,
        overlay: Option<OverlayLayer<'_>>,
    ) -> Result<(), String> {
        if src_w == 0 || src_h == 0 || pixels.len() < (src_w as usize) * (src_h as usize) {
            return Ok(());
        }
        unsafe {
            ensure_dyn_texture(
                &self.gl,
                &mut self.fb_tex,
                &mut self.fb_w,
                &mut self.fb_h,
                src_w,
                src_h,
            )?;
            (self.gl.glBindTexture)(GL_TEXTURE_2D, self.fb_tex);
            (self.gl.glTexSubImage2D)(
                GL_TEXTURE_2D,
                0,
                0,
                0,
                src_w as c_int,
                src_h as c_int,
                GL_BGRA,
                GL_UNSIGNED_BYTE,
                pixels.as_ptr() as *const c_void,
            );
        }
        let (out_w, out_h) = unsafe { self.window_size() };
        self.run_upscale_and_overlay(self.fb_tex, src_w, src_h, cfg, overlay, false, out_w, out_h)
    }

    fn draw_scene(
        &mut self,
        scene: &TaScene,
        cfg: &PresentConfig,
        overlay: Option<OverlayLayer<'_>>,
    ) -> Result<(), String> {
        let iw = cfg.internal_w.max(scene.width);
        let ih = cfg.internal_h.max(scene.height);
        let prev_msaa = self.msaa_samples;
        let resized = iw != self.internal_w || ih != self.internal_h;
        self.ensure_internal_targets(iw, ih, cfg.msaa_samples)?;
        if scene.scene_id != self.last_scene_id || resized || self.msaa_samples != prev_msaa {
            self.render_3d_scene_to_internal(scene, cfg.aniso_16x)?;
            self.last_scene_id = scene.scene_id;
        }
        let (out_w, out_h) = unsafe { self.window_size() };
        let depth_valid = cfg.cinematic_fx && self.msaa_samples == 1 && self.depth_tex != 0;
        self.run_upscale_and_overlay(
            self.scene_tex,
            self.internal_w,
            self.internal_h,
            cfg,
            overlay,
            depth_valid,
            out_w,
            out_h,
        )
    }

    fn swap(&self) {
        unsafe { (self.glx.swap_buffers)(self.display, self.xid) };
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
        self.draw_scene(scene, cfg, overlay)?;
        self.swap();
        Ok(())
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
        self.draw_framebuffer(pixels, src_w, src_h, cfg, overlay)?;
        self.swap();
        Ok(())
    }
}

impl Drop for GpuRenderer {
    fn drop(&mut self) {
        unsafe {
            let gl = &self.gl;
            for p in [self.prog_pvr2, self.prog_up, self.prog_overlay] {
                if p != 0 {
                    (gl.glDeleteProgram)(p);
                }
            }
            for s in [self.samp_linear, self.samp_point] {
                if s != 0 {
                    (gl.glDeleteSamplers)(1, &s);
                }
            }
            if self.vao_scene != 0 {
                (gl.glDeleteVertexArrays)(1, &self.vao_scene);
            }
            if self.vao_fs != 0 {
                (gl.glDeleteVertexArrays)(1, &self.vao_fs);
            }
            if self.vbo != 0 {
                (gl.glDeleteBuffers)(1, &self.vbo);
            }
            for tex in [self.scene_tex, self.depth_tex, self.fb_tex, self.ov_tex, self.dummy_tex] {
                if tex != 0 {
                    (gl.glDeleteTextures)(1, &tex);
                }
            }
            for fbo in [self.scene_fbo, self.msaa_fbo] {
                if fbo != 0 {
                    (gl.glDeleteFramebuffers)(1, &fbo);
                }
            }
            for rb in [self.msaa_color, self.msaa_depth] {
                if rb != 0 {
                    (gl.glDeleteRenderbuffers)(1, &rb);
                }
            }
            let tex_ids: Vec<u32> = self.tex_cache.values().map(|t| t.tex).collect();
            for tex in tex_ids {
                (gl.glDeleteTextures)(1, &tex);
            }
            (self.glx.make_current)(self.display, 0, std::ptr::null_mut());
            (self.glx.destroy_context)(self.display, self.context);
        }
    }
}
