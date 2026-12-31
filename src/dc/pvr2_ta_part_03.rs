fn texture_vram_footprint(tsp: u32, tcw: u32, text_ctrl: u32) -> (u32, usize, bool) {
    let tw = 8usize << ((tsp >> 3) & 7);
    let th = 8usize << (tsp & 7);
    let fmt = (tcw >> 27) & 7;
    let lw = ilog2(tw);
    let lh = ilog2(th);
    let mip = (tcw & (1 << 31)) != 0;
    let vq = (tcw & (1 << 30)) != 0;
    let pal = fmt == 5 || fmt == 6;
    let twid = pal || vq || (tcw & (1 << 26)) == 0;
    let stride = if !twid && (tcw & (1 << 25)) != 0 {
        ((text_ctrl & 31) * 32) as usize
    } else {
        0
    };
    let row = if stride > 0 { stride } else { tw };
    let base = (tcw & 0x001F_FFFF) << 3;
    let mut mipoff = 0usize;
    if mip && twid && lw == lh {
        if vq {
            for j in 0..lw {
                mipoff += if j == 0 { 1 } else { 1usize << (2 * (j - 1)) };
            }
        } else {
            mipoff = 3;
            for j in 0..lw {
                mipoff += 1usize << (2 * j);
            }
        }
    }
    let bytes = if vq {
        2048 + mipoff + ((tw * th) / 4).max(1)
    } else if fmt == 5 {
        (mipoff + tw * th).div_ceil(2)
    } else if fmt == 6 {
        mipoff + tw * th
    } else if twid {
        2 * (mipoff + tw * th)
    } else {
        2 * (th * row)
    };
    (base, bytes.max(1), pal)
}

fn decode_texture_raw_yuv(mem: &Memory, tsp: u32, tcw: u32, text_ctrl: u32) -> (u32, u32, Vec<u8>) {
    let tw = 8usize << ((tsp >> 3) & 7);
    let th = 8usize << (tsp & 7);
    let lw = ilog2(tw);
    let lh = ilog2(th);
    let mip = (tcw & (1 << 31)) != 0;
    let twid = (tcw & (1 << 26)) == 0;
    let stride = if !twid && (tcw & (1 << 25)) != 0 {
        ((text_ctrl & 31) * 32) as usize
    } else {
        0
    };
    let row = if stride > 0 { stride as u32 } else { tw as u32 };
    let base = (tcw & 0x001F_FFFF) << 3;
    let mut mipoff = 0u32;
    if mip && twid && lw == lh {
        mipoff = 3;
        for j in 0..lw {
            mipoff += 1u32 << (2 * j);
        }
    }
    let vram = &mem.vram;
    let mut rgba = Vec::with_capacity(tw * th * 4);
    for y in 0..th {
        for x in 0..tw {
            let xu = x as u32;
            let yu = y as u32;
            let i0 = if twid {
                twiddle(xu & !1, yu, lw, lh).wrapping_add(mipoff)
            } else {
                yu * row + (xu & !1)
            };
            let i1 = if twid {
                twiddle(xu | 1, yu, lw, lh).wrapping_add(mipoff)
            } else {
                i0 + 1
            };
            let a = read_vram16(vram, base.wrapping_add(2 * i0));
            let b = read_vram16(vram, base.wrapping_add(2 * i1));
            let yy = ((if (x & 1) != 0 { b } else { a }) >> 8) as u8;
            rgba.push(yy);
            rgba.push((a & 0xFF) as u8);
            rgba.push((b & 0xFF) as u8);
            rgba.push(0xFF);
        }
    }
    (tw as u32, th as u32, rgba)
}

fn ensure_gpu_texture(
    mem: &mut Memory,
    scene_textures: &mut HashMap<u64, std::sync::Arc<GpuTexture>>,
    stats: &mut RenderStats,
    tsp: u32,
    tcw: u32,
    pal_ctrl: u32,
    text_ctrl: u32,
) -> u64 {
    let stride = if (tcw & (1 << 25)) != 0 { (text_ctrl & 31) * 32 } else { 0 };
    let key = tex_key(tsp, tcw, stride);
    if scene_textures.contains_key(&key) {
        return key;
    }
    stats.textures += 1;
    let (base, byte_len, is_pal) = texture_vram_footprint(tsp, tcw, text_ctrl);
    let mut cur_gen = mem.vram_max_gen(base, byte_len).max(1);
    if is_pal {
        cur_gen = cur_gen
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ mem.pal_gen
            ^ (pal_ctrl as u64);
        if cur_gen == 0 {
            cur_gen = 1;
        }
    }
    if let Some(cached) = mem.decoded_tex_cache.get(&key) {
        if cached.content_gen == cur_gen {
            scene_textures.insert(key, std::sync::Arc::clone(cached));
            return key;
        }
    }
    let fmt = (tcw >> 27) & 7;
    let vq = (tcw & (1 << 30)) != 0;
    let gpu_tex = if fmt == 3 && !vq {
        let (w, h, rgba) = decode_texture_raw_yuv(mem, tsp, tcw, text_ctrl);
        std::sync::Arc::new(GpuTexture {
            width: w,
            height: h,
            rgba,
            is_yuv: true,
            content_gen: cur_gen,
        })
    } else {
        let tex = decode_texture(mem, tsp, tcw, pal_ctrl, text_ctrl);
        let mut rgba = Vec::with_capacity(tex.px.len() * 4);
        for &argb in &tex.px {
            rgba.push(((argb >> 16) & 0xFF) as u8);
            rgba.push(((argb >> 8) & 0xFF) as u8);
            rgba.push((argb & 0xFF) as u8);
            rgba.push(((argb >> 24) & 0xFF) as u8);
        }
        std::sync::Arc::new(GpuTexture {
            width: tex.w as u32,
            height: tex.h as u32,
            rgba,
            is_yuv: false,
            content_gen: cur_gen,
        })
    };
    if mem.decoded_tex_cache.len() > 512 {
        mem.decoded_tex_cache.clear();
    }
    mem.decoded_tex_cache.insert(key, std::sync::Arc::clone(&gpu_tex));
    scene_textures.insert(key, gpu_tex);
    key
}

/// Extracts a GPU-ready `TaScene` from submitted TA packets without CPU pixel rasterization.
pub fn extract_scene(mem: &mut Memory, packets: &[[u8; 32]], scene_id: u64) -> TaScene {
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
    let alpha_ref = (mem.pvr_reg(REG_PT_ALPHA_REF) & 0xFF) as f32 / 255.0;
    let pal_ctrl = mem.pvr_reg(REG_PAL_RAM_CTRL);
    let text_ctrl = mem.pvr_reg(REG_TEXT_CONTROL);

    let mut polys: Vec<Poly> = Vec::new();
    let mut lists: [Vec<Tri>; 5] = Default::default();
    let mut textures: HashMap<u64, std::sync::Arc<GpuTexture>> = HashMap::new();
    let mut user_clip: Option<ClipRect> = None;

    // Background color from ISP_BACKGND_T + PARAM_BASE.
    let bt = mem.pvr_reg(REG_ISP_BACKGND_T);
    let bg_addr = (mem.pvr_reg(REG_PARAM_BASE) & 0x00F0_0000)
        .wrapping_add(((bt >> 3) & 0x001F_FFFF) * 4);
    let bg_isp = read_vram32_interleaved(&mem.vram, bg_addr);
    let bg_tsp = read_vram32_interleaved(&mem.vram, bg_addr.wrapping_add(4));
    let bg_tcw = read_vram32_interleaved(&mem.vram, bg_addr.wrapping_add(8));
    let bg_tex = (bg_isp & (1 << 25)) != 0;
    let bg_uv16 = (bg_isp & (1 << 22)) != 0;
    let bg_q = bg_addr.wrapping_add(24 + if bg_tex { if bg_uv16 { 4 } else { 8 } } else { 0 });
    let bg_c = Col::unpack(read_vram32_interleaved(&mem.vram, bg_q));
    let bg_color = [bg_c.r, bg_c.g, bg_c.b, 1.0];
    polys.push(Poly {
        pcw: if bg_tex { 8 } else { 0 },
        isp: bg_isp,
        tsp: bg_tsp,
        _tcw: bg_tcw,
        clip: None,
        tex_key: None,
    });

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
                let tk = if (isp & (1 << 25)) != 0 {
                    Some(ensure_gpu_texture(mem, &mut textures, &mut stats, tsp, tcw, pal_ctrl, text_ctrl))
                } else {
                    None
                };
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
                let tk = if (pcw & 8) != 0 {
                    Some(ensure_gpu_texture(mem, &mut textures, &mut stats, tsp, tcw, pal_ctrl, text_ctrl))
                } else {
                    None
                };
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

    let mut vertices: Vec<GpuVertex> = Vec::with_capacity(stats.tris as usize * 3);
    let mut batches: Vec<GpuBatch> = Vec::new();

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
            let p = &polys[tri.poly];
            let gouraud = (p.pcw & 2) != 0;
            let flat_base = tri.v[2].base;
            let flat_off = tri.v[2].off;
            let clip = p.clip.map(|r| [r.x0, r.y0, r.x1, r.y1]);
            let can_merge = batches.last().is_some_and(|b| {
                b.list == list as u8
                    && b.tex_key == p.tex_key
                    && b.tsp == p.tsp
                    && b.isp == p.isp
                    && b.pcw == p.pcw
                    && b.clip == clip
            });
            if !can_merge {
                batches.push(GpuBatch {
                    start: vertices.len() as u32,
                    count: 0,
                    list: list as u8,
                    tex_key: p.tex_key,
                    pcw: p.pcw,
                    isp: p.isp,
                    tsp: p.tsp,
                    clip,
                });
            }
            for vx in &tri.v {
                let (bc, oc) = if gouraud { (vx.base, vx.off) } else { (flat_base, flat_off) };
                vertices.push(GpuVertex {
                    pos: [vx.x, vx.y, vx.z],
                    uv: [vx.u, vx.v],
                    base: [bc.r, bc.g, bc.b, bc.a],
                    off: [oc.r, oc.g, oc.b, oc.a],
                });
            }
            if let Some(last) = batches.last_mut() {
                last.count += 3;
            }
        }
    }

    TaScene {
        scene_id,
        width: width as u32,
        height: height as u32,
        bg_color,
        bg_depth,
        alpha_ref,
        vertices,
        batches,
        textures,
        stats,
    }
}

