fn read_packet_words(packets: &[[u8; 32]], idx: usize, w: &mut [u32; 16]) {
    let p0 = &packets[idx];
    for i in 0..8 {
        w[i] = u32::from_le_bytes(p0[i * 4..i * 4 + 4].try_into().unwrap());
    }
    if idx + 1 < packets.len() {
        let p1 = &packets[idx + 1];
        for i in 0..8 {
            w[8 + i] = u32::from_le_bytes(p1[i * 4..i * 4 + 4].try_into().unwrap());
        }
    } else {
        w[8..].fill(0);
    }
}

fn raster_tri(
    fb: &mut [u32],
    depth: &mut [f32],
    width: usize,
    height: usize,
    polys: &[Poly],
    textures: &HashMap<u64, Tex>,
    tri: &Tri,
    list: usize,
    background: bool,
    alpha_ref: u32,
) {
    let p = &polys[tri.poly];
    let a = tri.v[0];
    let mut b = tri.v[1];
    let mut c = tri.v[2];
    let flat_base = c.base;
    let flat_off = c.off;
    let mut area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
    if area < 0.0 {
        std::mem::swap(&mut b, &mut c);
        area = -area;
    }
    if !(area > 0.0) || !area.is_finite() {
        return;
    }
    let gouraud = (p.isp & (1 << 23)) != 0;
    let tex = p.tex_key.and_then(|k| textures.get(&k));
    if !background && tex.is_none() && (p.isp & (1 << 25)) != 0 {
        return;
    }
    let cmp = p.isp >> 29;
    let zwrite = (p.isp & (1 << 26)) == 0 && list != 2;

    let (mut x0, mut x1, mut y0, mut y1) = if background {
        (0i32, width as i32 - 1, 0i32, height as i32 - 1)
    } else {
        (
            a.x.min(b.x).min(c.x).floor().max(0.0) as i32,
            a.x.max(b.x).max(c.x).ceil().min(width as f32 - 1.0) as i32,
            a.y.min(b.y).min(c.y).floor().max(0.0) as i32,
            a.y.max(b.y).max(c.y).ceil().min(height as f32 - 1.0) as i32,
        )
    };
    if !background {
        if let Some(clip) = p.clip {
            x0 = x0.max(clip.x0);
            y0 = y0.max(clip.y0);
            x1 = x1.min(clip.x1);
            y1 = y1.min(clip.y1);
        }
    }
    if x0 > x1 || y0 > y1 {
        return;
    }
    let inv = 1.0 / area;
    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        let row = (y as usize) * width;
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let l0 = ((b.x - px) * (c.y - py) - (c.x - px) * (b.y - py)) * inv;
            let l1 = ((c.x - px) * (a.y - py) - (a.x - px) * (c.y - py)) * inv;
            let l2 = 1.0 - l0 - l1;
            if !background && (l0 < 0.0 || l1 < 0.0 || l2 < 0.0) {
                continue;
            }
            let z = l0 * a.z + l1 * b.z + l2 * c.z;
            let idx = row + x as usize;
            if !background && !depth_pass(cmp, z, depth[idx]) {
                continue;
            }
            let mut q0 = l0 * a.z;
            let mut q1 = l1 * b.z;
            let mut q2 = l2 * c.z;
            let qs = q0 + q1 + q2;
            if qs.is_finite() && qs > 1e-20 {
                let iq = 1.0 / qs;
                q0 *= iq;
                q1 *= iq;
                q2 *= iq;
            } else {
                q0 = l0;
                q1 = l1;
                q2 = l2;
            }
            let (base, off) = if gouraud {
                let mix = |ca: Col, cb: Col, cc: Col| Col {
                    a: q0 * ca.a + q1 * cb.a + q2 * cc.a,
                    r: q0 * ca.r + q1 * cb.r + q2 * cc.r,
                    g: q0 * ca.g + q1 * cb.g + q2 * cc.g,
                    b: q0 * ca.b + q1 * cb.b + q2 * cc.b,
                };
                (mix(a.base, b.base, c.base), mix(a.off, b.off, c.off))
            } else {
                (flat_base, flat_off)
            };
            let u = q0 * a.u + q1 * b.u + q2 * c.u;
            let v = q0 * a.v + q1 * b.v + q2 * c.v;
            let mut src = shade(p, tex, u, v, base, off);
            if list == 4 && (src >> 24) < alpha_ref {
                continue;
            }
            if list == 2 {
                src = blend(p.tsp, src, fb[idx]);
            }
            fb[idx] = src;
            if zwrite && !background {
                depth[idx] = z;
            }
        }
    }
}

fn write_framebuffer(mem: &mut Memory, fb: &[u32], width: usize, height: usize) {
    let fb_w_sof1 = mem.pvr_reg(REG_FB_W_SOF1) & 0x007F_FFFC;
    let fb_w_ctrl = mem.pvr_reg(REG_FB_W_CTRL);
    let packmode = fb_w_ctrl & 7;
    let kval = ((fb_w_ctrl >> 8) & 0xFF) as u8;
    let bpp = match packmode {
        4 => 3usize,
        5 | 6 => 4usize,
        _ => 2usize,
    };
    let raw_stride = ((mem.pvr_reg(REG_FB_W_LINESTRIDE) & 0x1FF) * 8) as usize;
    let stride_bytes = if raw_stride >= width * bpp { raw_stride } else { width * bpp };

    let mut write_byte = |addr32: u32, val: u8| {
        let o = vram32_offset(addr32);
        if o < mem.vram.len() {
            mem.vram[o] = val;
        }
    };

    for y in 0..height {
        let row_addr = fb_w_sof1.wrapping_add((y * stride_bytes) as u32);
        let row_px = &fb[y * width..(y + 1) * width];
        match packmode {
            0..=3 => {
                for (x, &argb) in row_px.iter().enumerate() {
                    let a = ((argb >> 24) & 0xFF) as u8;
                    let r = (argb >> 16) & 0xFF;
                    let g = (argb >> 8) & 0xFF;
                    let b = argb & 0xFF;
                    let c: u16 = match packmode {
                        0 => (((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3)) as u16,
                        1 => (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16,
                        2 => (((a as u32 >> 4) << 12) | ((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4)) as u16,
                        _ => {
                            let bit = if a >= kval { 0x8000 } else { 0 };
                            (bit | ((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3)) as u16
                        }
                    };
                    let bytes = c.to_le_bytes();
                    let addr = row_addr.wrapping_add((x * 2) as u32);
                    write_byte(addr, bytes[0]);
                    write_byte(addr.wrapping_add(1), bytes[1]);
                }
            }
            4 => {
                for (x, &argb) in row_px.iter().enumerate() {
                    let addr = row_addr.wrapping_add((x * 3) as u32);
                    write_byte(addr, (argb & 0xFF) as u8);
                    write_byte(addr.wrapping_add(1), ((argb >> 8) & 0xFF) as u8);
                    write_byte(addr.wrapping_add(2), ((argb >> 16) & 0xFF) as u8);
                }
            }
            _ => {
                for (x, &argb) in row_px.iter().enumerate() {
                    let addr = row_addr.wrapping_add((x * 4) as u32);
                    let a = if packmode == 6 { (argb >> 24) as u8 } else { 0xFF };
                    write_byte(addr, (argb & 0xFF) as u8);
                    write_byte(addr.wrapping_add(1), ((argb >> 8) & 0xFF) as u8);
                    write_byte(addr.wrapping_add(2), ((argb >> 16) & 0xFF) as u8);
                    write_byte(addr.wrapping_add(3), a);
                }
            }
        }
    }
}

/// Parse submitted TA packets and rasterize the current scene into `FB_W_SOF1`.
pub fn render_frame(mem: &mut Memory, packets: &[[u8; 32]]) -> RenderStats {
    let mut stats = RenderStats::default();
    let xc = mem.pvr_reg(REG_FB_X_CLIP);
    let yc = mem.pvr_reg(REG_FB_Y_CLIP);
    let w_cfg = ((xc >> 16) & 0x7FF) as usize + 1;
    let h_cfg = ((yc >> 16) & 0x3FF) as usize + 1;
    let width = if (320..=1280).contains(&w_cfg) { w_cfg } else { 640 };
    let height = if (240..=480).contains(&h_cfg) { h_cfg } else { 480 };
    let bg_z_raw = f32::from_bits(mem.pvr_reg(REG_ISP_BACKGND_D));
    let bg_depth = if bg_z_raw.is_finite() { bg_z_raw } else { 0.0 };
    let cull_val_raw = f32::from_bits(mem.pvr_reg(REG_FPU_CULL_VAL));
    let cull_val = if cull_val_raw.is_finite() { cull_val_raw } else { 0.0 };
    let alpha_ref = mem.pvr_reg(REG_PT_ALPHA_REF) & 0xFF;
    let pal_ctrl = mem.pvr_reg(REG_PAL_RAM_CTRL);
    let text_ctrl = mem.pvr_reg(REG_TEXT_CONTROL);

    let mut polys: Vec<Poly> = Vec::new();
    let mut lists: [Vec<Tri>; 5] = Default::default();
    let mut textures: HashMap<u64, Tex> = HashMap::new();
    let mut user_clip: Option<ClipRect> = None;

    let ensure_tex = |textures: &mut HashMap<u64, Tex>, stats: &mut RenderStats, tsp: u32, tcw: u32| -> u64 {
        let stride = if (tcw & (1 << 25)) != 0 { (text_ctrl & 31) * 32 } else { 0 };
        let key = tex_key(tsp, tcw, stride);
        if let std::collections::hash_map::Entry::Vacant(e) = textures.entry(key) {
            stats.textures += 1;
            e.insert(decode_texture(mem, tsp, tcw, pal_ctrl, text_ctrl));
        }
        key
    };

    // Parse background plane from ISP_BACKGND_T + PARAM_BASE.
    let bt = mem.pvr_reg(REG_ISP_BACKGND_T);
    let bg_addr = (mem.pvr_reg(REG_PARAM_BASE) & 0x00F0_0000)
        .wrapping_add(((bt >> 3) & 0x001F_FFFF) * 4);
    let skip = (bt >> 24) & 7;
    let bg_isp = read_vram32_interleaved(&mem.vram, bg_addr);
    let bg_tsp = read_vram32_interleaved(&mem.vram, bg_addr.wrapping_add(4));
    let bg_tcw = read_vram32_interleaved(&mem.vram, bg_addr.wrapping_add(8));
    let bg_tex = (bg_isp & (1 << 25)) != 0;
    let bg_uv16 = (bg_isp & (1 << 22)) != 0;
    let bg_tex_key = if bg_tex { Some(ensure_tex(&mut textures, &mut stats, bg_tsp, bg_tcw)) } else { None };
    let bg_poly = Poly {
        pcw: if bg_tex { 8 } else { 0 },
        isp: bg_isp,
        tsp: bg_tsp,
        _tcw: bg_tcw,
        clip: None,
        tex_key: bg_tex_key,
    };
    polys.push(bg_poly);
    let mut bg_tri = Tri {
        v: [Vtx::default(); 3],
        poly: 0,
        flip: false,
        seq: 0,
    };
    let mut va = bg_addr.wrapping_add(12);
    for k in 0..3 {
        let v = &mut bg_tri.v[k];
        v.x = f32::from_bits(read_vram32_interleaved(&mem.vram, va));
        v.y = f32::from_bits(read_vram32_interleaved(&mem.vram, va.wrapping_add(4)));
        v.z = f32::from_bits(read_vram32_interleaved(&mem.vram, va.wrapping_add(8)));
        let mut q = va.wrapping_add(12);
        if bg_tex {
            if bg_uv16 {
                let uvw = read_vram32_interleaved(&mem.vram, q);
                v.u = f32::from_bits(uvw & 0xFFFF_0000);
                v.v = f32::from_bits(uvw << 16);
                q = q.wrapping_add(4);
            } else {
                v.u = f32::from_bits(read_vram32_interleaved(&mem.vram, q));
                v.v = f32::from_bits(read_vram32_interleaved(&mem.vram, q.wrapping_add(4)));
                q = q.wrapping_add(8);
            }
        }
        v.base = Col::unpack(read_vram32_interleaved(&mem.vram, q));
        if bg_tex {
            v.off = Col::unpack(read_vram32_interleaved(&mem.vram, q.wrapping_add(4)));
        }
        va = va.wrapping_add(4 * (3 + skip));
    }

    // Parse TA parameter stream.
    let mut idx = 0usize;
    let mut cur_list: Option<usize> = None;
    let mut have_poly = false;
    let mut is_sprite = false;
    let mut is_modvol = false;
    let mut strip: Vec<Vtx> = Vec::new();
    let mut face = Col::default();
    let mut face_off = Col::default();
    let mut sprite_base = 0u32;
    let mut sprite_off = 0u32;
    let mut seq = 0u32;
    let mut w = [0u32; 16];

    while idx < packets.len() {
        read_packet_words(packets, idx, &mut w);
        let pcw = w[0];
        match pcw >> 29 {
            0 => {
                cur_list = None;
                have_poly = false;
                strip.clear();
                idx += 1;
            }
            1 => {
                let xmin = ((w[4] & 0x3F) * 32) as i32;
                let ymin = ((w[5] & 0x3F) * 32) as i32;
                let xmax = (((w[6] & 0x3F) + 1) * 32) as i32 - 1;
                let ymax = (((w[7] & 0x3F) + 1) * 32) as i32 - 1;
                user_clip = Some(ClipRect { x0: xmin, y0: ymin, x1: xmax, y1: ymax });
                idx += 1;
            }
            2 => {
                idx += 1;
            }
            4 => {
                let list = cur_list.unwrap_or(((pcw >> 24) & 7) as usize);
                cur_list = Some(list);
                strip.clear();
                is_sprite = false;
                if list == 1 || list == 3 || list > 4 {
                    is_modvol = true;
                    have_poly = list <= 4;
                    idx += 1;
                    continue;
                }
                is_modvol = false;
                let col = (pcw >> 4) & 3;
                let tex = (pcw & 8) != 0;
                let off = (pcw & 4) != 0;
                let vol = (pcw & 0x40) != 0;
                let hs_pkts = if (!vol && col == 2 && tex && off) || (vol && col == 2) { 2 } else { 1 };
                if idx + hs_pkts > packets.len() {
                    break;
                }
                if col == 2 {
                    if vol || hs_pkts == 2 {
                        face = Col::from_floats(&w[8..12]);
                    } else {
                        face = Col::from_floats(&w[4..8]);
                    }
                    if !vol && hs_pkts == 2 {
                        face_off = Col::from_floats(&w[12..16]);
                    }
                }
                let isp = isp_from(pcw, w[1]);
                let tsp = w[2];
                let tcw = w[3];
                let clip_mode = (pcw >> 16) & 3;
                let clip = if clip_mode == 2 { user_clip } else { None };
                let tk = if (isp & (1 << 25)) != 0 { Some(ensure_tex(&mut textures, &mut stats, tsp, tcw)) } else { None };
                polys.push(Poly { pcw, isp, tsp, _tcw: tcw, clip, tex_key: tk });
                stats.polys += 1;
                have_poly = true;
                idx += hs_pkts;
            }
            5 => {
                let list = cur_list.unwrap_or(((pcw >> 24) & 7) as usize);
                if list == 1 || list == 3 || list > 4 {
                    stats.bad_params += 1;
                    idx += 1;
                    continue;
                }
                cur_list = Some(list);
                strip.clear();
                is_modvol = false;
                is_sprite = true;
                let isp = isp_from(pcw, w[1]);
                let tsp = w[2];
                let tcw = w[3];
                let clip_mode = (pcw >> 16) & 3;
                let clip = if clip_mode == 2 { user_clip } else { None };
                let tk = if (pcw & 8) != 0 { Some(ensure_tex(&mut textures, &mut stats, tsp, tcw)) } else { None };
                polys.push(Poly { pcw, isp, tsp, _tcw: tcw, clip, tex_key: tk });
                sprite_base = w[4];
                sprite_off = w[5];
                stats.sprites += 1;
                have_poly = true;
                idx += 1;
            }
            7 => {
                let Some(list) = cur_list else {
                    stats.bad_params += 1;
                    idx += 1;
                    continue;
                };
                if !have_poly || list > 4 {
                    idx += 1;
                    continue;
                }
                if is_modvol {
                    idx += 2;
                    continue;
                }
                let poly_idx = polys.len() - 1;
                if is_sprite {
                    if idx + 2 > packets.len() {
                        break;
                    }
                    let mut v = [Vtx::default(); 4];
                    for i in 0..3 {
                        v[i].x = f32::from_bits(w[1 + 3 * i]);
                        v[i].y = f32::from_bits(w[2 + 3 * i]);
                        v[i].z = f32::from_bits(w[3 + 3 * i]);
                    }
                    v[3].x = f32::from_bits(w[10]);
                    v[3].y = f32::from_bits(w[11]);
                    let ux = v[1].x - v[0].x;
                    let uy = v[1].y - v[0].y;
                    let uz = v[1].z - v[0].z;
                    let wx = v[2].x - v[0].x;
                    let wy = v[2].y - v[0].y;
                    let wz = v[2].z - v[0].z;
                    let nx = uy * wz - uz * wy;
                    let ny = uz * wx - ux * wz;
                    let nz = ux * wy - uy * wx;
                    v[3].z = if nz.abs() > 1e-12 {
                        v[0].z - (nx * (v[3].x - v[0].x) + ny * (v[3].y - v[0].y)) / nz
                    } else {
                        v[0].z
                    };
                    for i in 0..3 {
                        v[i].u = f32::from_bits(w[13 + i] & 0xFFFF_0000);
                        v[i].v = f32::from_bits(w[13 + i] << 16);
                    }
                    v[3].u = v[0].u + v[2].u - v[1].u;
                    v[3].v = v[0].v + v[2].v - v[1].v;
                    let base = Col::unpack(sprite_base);
                    let off = Col::unpack(sprite_off);
                    for vx in &mut v {
                        vx.base = base;
                        vx.off = off;
                    }
                    for tri_v in [[v[0], v[1], v[2]], [v[0], v[2], v[3]]] {
                        lists[list].push(Tri { v: tri_v, poly: poly_idx, flip: false, seq });
                        seq += 1;
                        stats.tris += 1;
                    }
                    idx += 2;
                    continue;
                }
                let q = polys[poly_idx];
                let qcol = (q.pcw >> 4) & 3;
                let tex = (q.pcw & 8) != 0;
                let vol = (q.pcw & 0x40) != 0;
                let vs_pkts = if tex && ((!vol && qcol == 1) || vol) { 2 } else { 1 };
                if idx + vs_pkts > packets.len() {
                    break;
                }
                let v = parse_vertex(&w, &q, face, face_off);
                strip.push(v);
                if strip.len() >= 3 {
                    let k = strip.len();
                    let flip = ((k - 3) & 1) != 0;
                    lists[list].push(Tri {
                        v: [strip[k - 3], strip[k - 2], strip[k - 1]],
                        poly: poly_idx,
                        flip,
                        seq,
                    });
                    seq += 1;
                    stats.tris += 1;
                }
                if (pcw & (1 << 28)) != 0 {
                    strip.clear();
                }
                idx += vs_pkts;
            }
            _ => {
                stats.bad_params += 1;
                idx += 1;
            }
        }
    }

    // Initialize framebuffer and depth buffer with background plane.
    let mut fb = vec![0xFF00_0000u32; width * height];
    let mut depth = vec![bg_depth; width * height];
    let uniform_bg = !bg_tex
        && bg_tri.v[0].base.pack() == bg_tri.v[1].base.pack()
        && bg_tri.v[0].base.pack() == bg_tri.v[2].base.pack();
    if uniform_bg {
        let bg_color = shade(&polys[0], None, 0.0, 0.0, bg_tri.v[0].base, bg_tri.v[0].off);
        fb.fill(bg_color);
    } else {
        raster_tri(&mut fb, &mut depth, width, height, &polys, &textures, &bg_tri, 0, true, alpha_ref);
    }

    // Cull and rasterize lists: opaque (0), punch-through (4), translucent (2).
    let keep = |t: &Tri| -> bool {
        let p = &polys[t.poly];
        let (a, b, c) = (t.v[0], t.v[1], t.v[2]);
        let area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        if !area.is_finite() || area == 0.0 {
            return false;
        }
        let wind = if t.flip { -area } else { area };
        let cull = (p.isp >> 27) & 3;
        if cull != 0 && area.abs() * 0.5 < cull_val {
            return false;
        }
        if (cull == 2 && wind < 0.0) || (cull == 3 && wind > 0.0) {
            return false;
        }
        true
    };

    for &list in &[0usize, 4usize, 2usize] {
        let mut tris = std::mem::take(&mut lists[list]);
        if list == 2 {
            tris.sort_by(|a, b| {
                let za = (a.v[0].z + a.v[1].z + a.v[2].z) * (1.0 / 3.0);
                let zb = (b.v[0].z + b.v[1].z + b.v[2].z) * (1.0 / 3.0);
                za.total_cmp(&zb).then(a.seq.cmp(&b.seq))
            });
        }
        for tri in &tris {
            if !keep(tri) {
                stats.culled += 1;
                continue;
            }
            raster_tri(&mut fb, &mut depth, width, height, &polys, &textures, tri, list, false, alpha_ref);
        }
    }

    write_framebuffer(mem, &fb, width, height);
    stats
}

