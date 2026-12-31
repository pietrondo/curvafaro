impl GpuRenderer {
    fn upload_scene_textures(&mut self, scene: &TaScene) {
        self.frame_counter += 1;
        if self.tex_cache.len() > 512 {
            let cutoff = self.frame_counter.saturating_sub(120);
            let stale: Vec<u64> = self
                .tex_cache
                .iter()
                .filter(|(_, t)| t.last_used < cutoff)
                .map(|(k, _)| *k)
                .collect();
            for k in stale {
                if let Some(t) = self.tex_cache.remove(&k) {
                    unsafe { (self.gl.glDeleteTextures)(1, &t.tex) };
                }
            }
        }
        for (&key, tex) in &scene.textures {
            if tex.width == 0 || tex.height == 0 || tex.rgba.len() < (tex.width * tex.height * 4) as usize {
                continue;
            }
            let mut need_upload = false;
            let mut need_recreate = false;
            let content_hash = if tex.content_gen == 0 { hash_rgba(&tex.rgba) } else { 0 };
            if let Some(entry) = self.tex_cache.get_mut(&key) {
                entry.last_used = self.frame_counter;
                if entry.width == tex.width && entry.height == tex.height {
                    if tex.content_gen != 0 && entry.content_gen == tex.content_gen {
                        continue;
                    }
                    need_upload = if tex.content_gen != 0 {
                        entry.content_gen != tex.content_gen
                    } else {
                        entry.content_hash != content_hash
                    };
                    if need_upload {
                        entry.is_yuv = tex.is_yuv;
                        entry.content_gen = tex.content_gen;
                        entry.content_hash = content_hash;
                    }
                } else {
                    need_recreate = true;
                }
            }
            if need_upload {
                let id = self.tex_cache[&key].tex;
                unsafe {
                    (self.gl.glBindTexture)(GL_TEXTURE_2D, id);
                    (self.gl.glTexSubImage2D)(
                        GL_TEXTURE_2D,
                        0,
                        0,
                        0,
                        tex.width as c_int,
                        tex.height as c_int,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        tex.rgba.as_ptr() as *const c_void,
                    );
                }
                continue;
            }
            if need_recreate {
                if let Some(mut entry) = self.tex_cache.remove(&key) {
                    unsafe {
                        (self.gl.glDeleteTextures)(1, &entry.tex);
                        entry.tex = create_gl_texture(
                            &self.gl,
                            tex.width,
                            tex.height,
                            GL_RGBA8,
                            GL_RGBA,
                            GL_UNSIGNED_BYTE,
                            GL_LINEAR,
                            tex.rgba.as_ptr() as *const c_void,
                        );
                    }
                    entry.width = tex.width;
                    entry.height = tex.height;
                    entry.is_yuv = tex.is_yuv;
                    entry.content_gen = tex.content_gen;
                    entry.content_hash = content_hash;
                    entry.last_used = self.frame_counter;
                    self.tex_cache.insert(key, entry);
                }
                continue;
            }
            if !self.tex_cache.contains_key(&key) {
                let id = unsafe {
                    create_gl_texture(
                        &self.gl,
                        tex.width,
                        tex.height,
                        GL_RGBA8,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        GL_LINEAR,
                        tex.rgba.as_ptr() as *const c_void,
                    )
                };
                self.tex_cache.insert(
                    key,
                    GlTex {
                        tex: id,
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
}
