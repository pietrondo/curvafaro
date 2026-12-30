// SPDX-License-Identifier: GPL-2.0-or-later
//! PowerVR2 Tile Accelerator (TA) packet parser and software rasterizer.
//!
//! Derived from:
//! - bwalsh321/dc-recomp (`src/pvr/scene.cpp`, `src/pvr/render.cpp`, GPL-2.0)
//! - sp00nznet/dcrecomp (`src/hal/pvr2_ta.c`, GPL-2.0)

use std::collections::HashMap;

use crate::dc::mem::{vram32_offset, Memory, VRAM_SIZE};

const REG_PARAM_BASE: u32 = 0x005F_8020;
const REG_FB_W_CTRL: u32 = 0x005F_8048;
const REG_FB_W_LINESTRIDE: u32 = 0x005F_804C;
const REG_FB_W_SOF1: u32 = 0x005F_8060;
const REG_FB_X_CLIP: u32 = 0x005F_8068;
const REG_FB_Y_CLIP: u32 = 0x005F_806C;
const REG_FPU_CULL_VAL: u32 = 0x005F_8078;
const REG_ISP_BACKGND_D: u32 = 0x005F_8088;
const REG_ISP_BACKGND_T: u32 = 0x005F_808C;
const REG_TEXT_CONTROL: u32 = 0x005F_80E4;
const REG_PAL_RAM_CTRL: u32 = 0x005F_8108;
const REG_PT_ALPHA_REF: u32 = 0x005F_811C;
const REG_PALETTE_RAM: u32 = 0x005F_9000;

/// Summary metrics for one software-rendered frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    pub polys: u32,
    pub sprites: u32,
    pub tris: u32,
    pub culled: u32,
    pub textures: u32,
    pub bad_params: u32,
}

/// GPU-ready vertex in Dreamcast screen space (`pos = [x, y, inv_w]`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub base: [f32; 4],
    pub off: [f32; 4],
}

/// Contiguous triangle batch sharing PVR2 ISP/TSP/texture state.
#[derive(Clone, Copy, Debug)]
pub struct GpuBatch {
    pub start: u32,
    pub count: u32,
    pub list: u8,
    pub tex_key: Option<u64>,
    pub pcw: u32,
    pub isp: u32,
    pub tsp: u32,
    pub clip: Option<[i32; 4]>,
}

/// Decoded RGBA8 (`R8G8B8A8_UNORM`) texture ready for GPU upload.
#[derive(Clone, Debug)]
pub struct GpuTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// True when `rgba` packs raw PVR2 YUV422 bytes (`R=Y, G=U, B=V, A=255`) for GPU shader decode.
    pub is_yuv: bool,
    /// Non-zero VRAM/palette generation stamp (0 for synthetic test textures).
    pub content_gen: u64,
}

/// Structured PVR2 TA scene extracted on `STARTRENDER` for hardware GPU rendering.
#[derive(Clone, Debug)]
pub struct TaScene {
    pub scene_id: u64,
    pub width: u32,
    pub height: u32,
    pub bg_color: [f32; 4],
    pub bg_depth: f32,
    pub alpha_ref: f32,
    pub vertices: Vec<GpuVertex>,
    pub batches: Vec<GpuBatch>,
    pub textures: HashMap<u64, std::sync::Arc<GpuTexture>>,
    pub stats: RenderStats,
}

#[derive(Clone, Copy, Debug, Default)]
struct Col {
    a: f32,
    r: f32,
    g: f32,
    b: f32,
}

impl Col {
    fn unpack(c: u32) -> Self {
        Self {
            a: ((c >> 24) & 0xFF) as f32 / 255.0,
            r: ((c >> 16) & 0xFF) as f32 / 255.0,
            g: ((c >> 8) & 0xFF) as f32 / 255.0,
            b: (c & 0xFF) as f32 / 255.0,
        }
    }

    fn from_floats(w: &[u32]) -> Self {
        Self {
            a: f32::from_bits(w[0]).clamp(0.0, 1.0),
            r: f32::from_bits(w[1]).clamp(0.0, 1.0),
            g: f32::from_bits(w[2]).clamp(0.0, 1.0),
            b: f32::from_bits(w[3]).clamp(0.0, 1.0),
        }
    }

    fn scale_rgb(self, intensity: f32) -> Self {
        Self {
            a: self.a,
            r: (self.r * intensity).clamp(0.0, 1.0),
            g: (self.g * intensity).clamp(0.0, 1.0),
            b: (self.b * intensity).clamp(0.0, 1.0),
        }
    }

    fn pack(self) -> u32 {
        let a = (self.a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let r = (self.r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let g = (self.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let b = (self.b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        (a << 24) | (r << 16) | (g << 8) | b
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Vtx {
    x: f32,
    y: f32,
    z: f32,
    u: f32,
    v: f32,
    base: Col,
    off: Col,
}

#[derive(Clone, Copy, Debug)]
struct ClipRect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

#[derive(Clone, Copy, Debug)]
struct Poly {
    pcw: u32,
    isp: u32,
    tsp: u32,
    _tcw: u32,
    clip: Option<ClipRect>,
    tex_key: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
struct Tri {
    v: [Vtx; 3],
    poly: usize,
    flip: bool,
    seq: u32,
}

struct Tex {
    w: usize,
    h: usize,
    px: Vec<u32>,
}

#[inline]
fn isp_from(pcw: u32, isp: u32) -> u32 {
    (isp & !0x03C0_0000) | ((pcw & 0xF) << 22)
}

#[inline]
fn ilog2(x: usize) -> u32 {
    let mut k = 0;
    while (1usize << k) < x {
        k += 1;
    }
    k
}

#[inline]
fn twiddle(x: u32, y: u32, lw: u32, lh: u32) -> u32 {
    let m = lw.min(lh);
    let mut r = 0u32;
    for i in 0..m {
        r |= (((y >> i) & 1) << (2 * i)) | (((x >> i) & 1) << (2 * i + 1));
    }
    let rem = if lw > lh { x } else { y };
    r | ((rem >> m) << (2 * m))
}

#[inline]
fn expand5(v: u32) -> u32 {
    (v << 3) | (v >> 2)
}

#[inline]
fn argb1555(c: u32) -> u32 {
    let a = if c & 0x8000 != 0 { 0xFF00_0000 } else { 0 };
    a | (expand5((c >> 10) & 31) << 16) | (expand5((c >> 5) & 31) << 8) | expand5(c & 31)
}

#[inline]
fn argb565(c: u32) -> u32 {
    let g = (c >> 5) & 63;
    0xFF00_0000
        | (expand5((c >> 11) & 31) << 16)
        | (((g << 2) | (g >> 4)) << 8)
        | expand5(c & 31)
}

#[inline]
fn argb4444(c: u32) -> u32 {
    (((c >> 12) & 15) * 17) << 24
        | (((c >> 8) & 15) * 17) << 16
        | (((c >> 4) & 15) * 17) << 8
        | ((c & 15) * 17)
}

#[inline]
fn yuv422(y: i32, u: i32, v: i32) -> u32 {
    let r = (y as f32 + 1.375 * (v - 128) as f32).clamp(0.0, 255.0) as u32;
    let g = (y as f32 - 0.34375 * (u - 128) as f32 - 0.6875 * (v - 128) as f32).clamp(0.0, 255.0)
        as u32;
    let b = (y as f32 + 1.71875 * (u - 128) as f32).clamp(0.0, 255.0) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

#[inline]
fn read_vram8(vram: &[u8], off: u32) -> u8 {
    vram[(off as usize) & (VRAM_SIZE - 1)]
}

#[inline]
fn read_vram16(vram: &[u8], off: u32) -> u32 {
    let lo = read_vram8(vram, off) as u32;
    let hi = read_vram8(vram, off.wrapping_add(1)) as u32;
    lo | (hi << 8)
}

#[inline]
fn read_vram32_interleaved(vram: &[u8], addr32: u32) -> u32 {
    let o = vram32_offset(addr32 & !3);
    if o + 4 <= vram.len() {
        u32::from_le_bytes([vram[o], vram[o + 1], vram[o + 2], vram[o + 3]])
    } else {
        0
    }
}

fn palette_color(mem: &Memory, pal_ctrl: u32, idx: u32) -> u32 {
    let entry = mem.pvr_reg(REG_PALETTE_RAM + (idx & 1023) * 4);
    match pal_ctrl & 3 {
        0 => argb1555(entry),
        1 => argb565(entry),
        2 => argb4444(entry),
        _ => entry,
    }
}

fn tex_key(tsp: u32, tcw: u32, stride: u32) -> u64 {
    ((tcw as u64) << 32) | ((tsp & 0x3F) as u64) | ((stride as u64) << 8)
}

fn decode_texture(mem: &Memory, tsp: u32, tcw: u32, pal_ctrl: u32, text_ctrl: u32) -> Tex {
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
    let row = if stride > 0 { stride as u32 } else { tw as u32 };
    let base = (tcw & 0x001F_FFFF) << 3;
    let pal_sel = (tcw >> 21) & 63;

    let mut mipoff = 0u32;
    if mip && twid && lw == lh {
        if vq {
            for j in 0..lw {
                mipoff += if j == 0 { 1 } else { 1u32 << (2 * (j - 1)) };
            }
        } else {
            mipoff = 3;
            for j in 0..lw {
                mipoff += 1u32 << (2 * j);
            }
        }
    }

    let vram = &mem.vram;
    let mut px = vec![0xFFFF_00FFu32; tw * th];
    for y in 0..th {
        for x in 0..tw {
            let xu = x as u32;
            let yu = y as u32;
            let c = if vq {
                let idx_off = if lw > 0 && lh > 0 {
                    twiddle(xu >> 1, yu >> 1, lw - 1, lh - 1)
                } else {
                    0
                };
                let idx = read_vram8(vram, base.wrapping_add(2048 + mipoff + idx_off)) as u32;
                let entry_off = base.wrapping_add(idx * 8 + 2 * ((yu & 1) | ((xu & 1) << 1)));
                let e = read_vram16(vram, entry_off);
                match fmt {
                    1 => argb565(e),
                    2 => argb4444(e),
                    _ => argb1555(e),
                }
            } else {
                let i = if twid {
                    twiddle(xu, yu, lw, lh).wrapping_add(mipoff)
                } else {
                    yu * row + xu
                };
                match fmt {
                    0 => argb1555(read_vram16(vram, base.wrapping_add(2 * i))),
                    1 => argb565(read_vram16(vram, base.wrapping_add(2 * i))),
                    2 => argb4444(read_vram16(vram, base.wrapping_add(2 * i))),
                    3 => {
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
                        let yy = ((if (x & 1) != 0 { b } else { a }) >> 8) as i32;
                        yuv422(yy, (a & 255) as i32, (b & 255) as i32)
                    }
                    4 => 0xFF80_8080,
                    5 => {
                        let byte = read_vram8(vram, base.wrapping_add(i / 2)) as u32;
                        let nibble = if (i & 1) != 0 { byte >> 4 } else { byte & 15 };
                        palette_color(mem, pal_ctrl, (pal_sel << 4) | nibble)
                    }
                    6 => {
                        let idx = read_vram8(vram, base.wrapping_add(i)) as u32;
                        palette_color(mem, pal_ctrl, ((pal_sel >> 4) << 8) | idx)
                    }
                    _ => 0xFFFF_00FF,
                }
            };
            px[y * tw + x] = c;
        }
    }
    Tex { w: tw, h: th, px }
}

#[inline]
fn texel_index(i: i32, size: usize, flip: bool, clamp: bool) -> usize {
    let s = size as i32;
    if clamp {
        i.clamp(0, s - 1) as usize
    } else if flip {
        let period = 2 * s;
        let m = i.rem_euclid(period);
        (if m < s { m } else { period - 1 - m }) as usize
    } else {
        (i & (s - 1)) as usize
    }
}

fn shade(p: &Poly, tex: Option<&Tex>, u: f32, v: f32, base_in: Col, off: Col) -> u32 {
    let mut base = base_in;
    let tsp = p.tsp;
    let isp = p.isp;
    if (tsp & (1 << 20)) == 0 {
        base.a = 1.0;
    }
    let mut c = base;
    if let Some(tex) = tex {
        let fu = (tsp & (1 << 18)) != 0;
        let fv = (tsp & (1 << 17)) != 0;
        let cu = (tsp & (1 << 16)) != 0;
        let cv = (tsp & (1 << 15)) != 0;
        let mut t = if ((tsp >> 13) & 3) != 0 {
            let tu = u * tex.w as f32 - 0.5;
            let tv = v * tex.h as f32 - 0.5;
            let x0f = tu.floor();
            let y0f = tv.floor();
            let ax = tu - x0f;
            let ay = tv - y0f;
            let x0 = x0f as i32;
            let y0 = y0f as i32;
            let xa = texel_index(x0, tex.w, fu, cu);
            let xb = texel_index(x0 + 1, tex.w, fu, cu);
            let ya = texel_index(y0, tex.h, fv, cv);
            let yb = texel_index(y0 + 1, tex.h, fv, cv);
            let p00 = tex.px[ya * tex.w + xa];
            let p10 = tex.px[ya * tex.w + xb];
            let p01 = tex.px[yb * tex.w + xa];
            let p11 = tex.px[yb * tex.w + xb];
            let ch = |sh: u32| -> f32 {
                let a0 = ((p00 >> sh) & 255) as f32 * (1.0 - ax) + ((p10 >> sh) & 255) as f32 * ax;
                let a1 = ((p01 >> sh) & 255) as f32 * (1.0 - ax) + ((p11 >> sh) & 255) as f32 * ax;
                (a0 * (1.0 - ay) + a1 * ay) / 255.0
            };
            Col {
                a: ch(24),
                r: ch(16),
                g: ch(8),
                b: ch(0),
            }
        } else {
            let tx = texel_index((u * tex.w as f32).floor() as i32, tex.w, fu, cu);
            let ty = texel_index((v * tex.h as f32).floor() as i32, tex.h, fv, cv);
            Col::unpack(tex.px[ty * tex.w + tx])
        };
        if (tsp & (1 << 19)) != 0 {
            t.a = 1.0;
        }
        c = match (tsp >> 6) & 3 {
            0 => t,
            1 => Col {
                a: t.a,
                r: t.r * base.r,
                g: t.g * base.g,
                b: t.b * base.b,
            },
            2 => Col {
                a: base.a,
                r: t.r * t.a + base.r * (1.0 - t.a),
                g: t.g * t.a + base.g * (1.0 - t.a),
                b: t.b * t.a + base.b * (1.0 - t.a),
            },
            _ => Col {
                a: t.a * base.a,
                r: t.r * base.r,
                g: t.g * base.g,
                b: t.b * base.b,
            },
        };
        if (isp & (1 << 24)) != 0 {
            c.r += off.r;
            c.g += off.g;
            c.b += off.b;
        }
    }
    c.pack()
}

fn blend(tsp: u32, src_u: u32, dst_u: u32) -> u32 {
    let s = Col::unpack(src_u);
    let d = Col::unpack(dst_u);
    let factor = |f: u32, other: Col| -> Col {
        match f {
            0 => Col { a: 0.0, r: 0.0, g: 0.0, b: 0.0 },
            1 => Col { a: 1.0, r: 1.0, g: 1.0, b: 1.0 },
            2 => other,
            3 => Col { a: 1.0 - other.a, r: 1.0 - other.r, g: 1.0 - other.g, b: 1.0 - other.b },
            4 => Col { a: s.a, r: s.a, g: s.a, b: s.a },
            5 => Col { a: 1.0 - s.a, r: 1.0 - s.a, g: 1.0 - s.a, b: 1.0 - s.a },
            6 => Col { a: d.a, r: d.a, g: d.a, b: d.a },
            _ => Col { a: 1.0 - d.a, r: 1.0 - d.a, g: 1.0 - d.a, b: 1.0 - d.a },
        }
    };
    let fs = factor(tsp >> 29, d);
    let fd = factor((tsp >> 26) & 7, s);
    Col {
        a: s.a * fs.a + d.a * fd.a,
        r: s.r * fs.r + d.r * fd.r,
        g: s.g * fs.g + d.g * fd.g,
        b: s.b * fs.b + d.b * fd.b,
    }
    .pack()
}

#[inline]
fn depth_pass(cmp: u32, z: f32, old: f32) -> bool {
    match cmp {
        0 => false,
        1 => z < old,
        2 => z == old,
        3 => z <= old,
        4 => z > old,
        5 => z != old,
        6 => z >= old,
        _ => true,
    }
}

fn parse_vertex(w: &[u32], q: &Poly, face: Col, face_off: Col) -> Vtx {
    let pcw = q.pcw;
    let col = (pcw >> 4) & 3;
    let tex = (pcw & 8) != 0;
    let uv16 = (pcw & 1) != 0;
    let vol = (pcw & 0x40) != 0;
    let mut v = Vtx {
        x: f32::from_bits(w[1]),
        y: f32::from_bits(w[2]),
        z: f32::from_bits(w[3]),
        ..Default::default()
    };
    if !tex {
        v.base = if vol {
            if col == 0 { Col::unpack(w[4]) } else { face.scale_rgb(f32::from_bits(w[4])) }
        } else if col == 0 {
            Col::unpack(w[6])
        } else if col == 1 {
            Col::from_floats(&w[4..8])
        } else {
            face.scale_rgb(f32::from_bits(w[6]))
        };
        return v;
    }
    if uv16 {
        v.u = f32::from_bits(w[4] & 0xFFFF_0000);
        v.v = f32::from_bits(w[4] << 16);
    } else {
        v.u = f32::from_bits(w[4]);
        v.v = f32::from_bits(w[5]);
    }
    if col == 0 {
        v.base = Col::unpack(w[6]);
        v.off = Col::unpack(w[7]);
    } else if col == 1 {
        v.base = Col::from_floats(&w[8..12]);
        v.off = Col::from_floats(&w[12..16]);
    } else {
        v.base = face.scale_rgb(f32::from_bits(w[6]));
        v.off = if vol { Col::default() } else { face_off.scale_rgb(f32::from_bits(w[7])) };
    }
    v
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dc::pvr2::display_frame;

    fn pack_pkt(words: [u32; 8]) -> [u8; 32] {
        let mut out = [0u8; 32];
        for (i, w) in words.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        out
    }

    fn setup_pvr_regs(mem: &mut Memory) {
        mem.write32(0xA05F_8020, 0x0040_0000); // PARAM_BASE
        mem.write32(0xA05F_8044, 0x0000_0005); // FB_R_CTRL: enable + RGB565
        mem.write32(0xA05F_8048, 0x0000_0009); // FB_W_CTRL: RGB565
        mem.write32(0xA05F_804C, 0x0000_00A0); // FB_W_LINESTRIDE: 640 * 2 bytes
        mem.write32(0xA05F_8050, 0x0020_0000); // FB_R_SOF1
        mem.write32(0xA05F_805C, 0x0017_7D3F); // FB_R_SIZE: 640x480 RGB565
        mem.write32(0xA05F_8060, 0x0020_0000); // FB_W_SOF1
        mem.write32(0xA05F_8068, 0x027F_0000); // FB_X_CLIP: 0..639
        mem.write32(0xA05F_806C, 0x01DF_0000); // FB_Y_CLIP: 0..479
        mem.write32(0xA05F_8088, 0x0000_0000); // ISP_BACKGND_D
    }

    #[test]
    fn renders_flat_opaque_triangle_into_fb_w_sof1() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);

        // Opaque polygon, packed color, flat shading, depth always (7 << 29).
        let packets = vec![
            pack_pkt([0x8080_0000, 0xE000_0000, 0x0000_0000, 0, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 10.0f32.to_bits(), 10.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xE000_0000, 100.0f32.to_bits(), 10.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xF000_0000, 10.0f32.to_bits(), 100.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0; 8]),
        ];
        let stats = render_frame(&mut mem, &packets);
        assert_eq!(stats.polys, 1);
        assert_eq!(stats.tris, 1);

        let frame = display_frame(&mem).expect("frame active");
        assert_eq!(frame.pixels[20 * 640 + 20], 0x00FF_0000);
        assert_eq!(frame.pixels[0], 0x0000_0000);
    }

    #[test]
    fn renders_textured_twiddled_rgb565_sprite() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);

        // Fill an 8x8 twiddled RGB565 texture at 64-bit VRAM offset 0x0010_0000 with pure green (0x07E0).
        let tex_base = 0x0010_0000usize;
        for i in 0..64 {
            let off = tex_base + i * 2;
            mem.vram[off..off + 2].copy_from_slice(&0x07E0u16.to_le_bytes());
        }
        // Sprite (para 5), textured (bit 3), opaque list 0, TSP decal (0), 8x8 (0), TCW RGB565 (1 << 27).
        let tcw = 0x0800_0000u32 | ((tex_base as u32) >> 3);
        let packets = vec![
            pack_pkt([0xA080_0008, 0xE000_0000, 0x0000_0000, tcw, 0xFFFF_FFFF, 0, 0, 0]),
            pack_pkt([
                0xF000_0000,
                16.0f32.to_bits(), 16.0f32.to_bits(), 1.0f32.to_bits(),
                48.0f32.to_bits(), 16.0f32.to_bits(), 1.0f32.to_bits(),
                48.0f32.to_bits(),
            ]),
            pack_pkt([
                48.0f32.to_bits(), 1.0f32.to_bits(),
                16.0f32.to_bits(), 48.0f32.to_bits(), 0,
                0x0000_0000, 0x3F80_0000, 0x3F80_3F80,
            ]),
            pack_pkt([0; 8]),
        ];
        let stats = render_frame(&mut mem, &packets);
        assert_eq!(stats.sprites, 1);
        assert_eq!(stats.tris, 2);
        assert_eq!(stats.textures, 1);

        let frame = display_frame(&mem).expect("frame active");
        let p = frame.pixels[32 * 640 + 32];
        assert_eq!(p, 0x0000_FC00); // RGB565 0x07E0 expanded in pvr2::pixel
    }

    #[test]
    fn decodes_vq_texture_and_blends_translucent_triangle() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);

        // VQ 8x8 RGB565 texture at 0x001000: codebook entry 0 is solid blue (0x001F).
        let base = 0x001000usize;
        for j in 0..4 {
            let off = base + j * 2;
            mem.vram[off..off + 2].copy_from_slice(&0x001Fu16.to_le_bytes());
        }
        let tex = decode_texture(&mem, 0, (1 << 30) | (1 << 27) | (base as u32 >> 3), 0, 0);
        assert_eq!((tex.w, tex.h), (8, 8));
        assert_eq!(tex.px[0], 0xFF00_00FF);

        // Opaque red triangle behind translucent 50% green triangle (src_alpha, inv_src_alpha).
        // TSP: src_blend=4 (src_alpha) << 29 | dst_blend=5 (inv_src_alpha) << 26 | use_alpha (1 << 20).
        let tsp_trans = (4 << 29) | (5 << 26) | (1 << 20);
        let packets = vec![
            pack_pkt([0x8080_0000, 0xE000_0000, 0, 0, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 0.0f32.to_bits(), 0.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xE000_0000, 64.0f32.to_bits(), 0.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xF000_0000, 0.0f32.to_bits(), 64.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0; 8]),
            pack_pkt([0x8280_0000, 0xE000_0000, tsp_trans, 0, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 0.0f32.to_bits(), 0.0f32.to_bits(), 0.8f32.to_bits(), 0, 0, 0x8000_FF00, 0]),
            pack_pkt([0xE000_0000, 64.0f32.to_bits(), 0.0f32.to_bits(), 0.8f32.to_bits(), 0, 0, 0x8000_FF00, 0]),
            pack_pkt([0xF000_0000, 0.0f32.to_bits(), 64.0f32.to_bits(), 0.8f32.to_bits(), 0, 0, 0x8000_FF00, 0]),
            pack_pkt([0; 8]),
        ];
        render_frame(&mut mem, &packets);
        let frame = display_frame(&mem).expect("frame active");
        let p = frame.pixels[10 * 640 + 10];
        let r = (p >> 16) & 0xFF;
        let g = (p >> 8) & 0xFF;
        assert!(r > 90 && r < 160, "expected blended red, got r={r} p={p:#x}");
        assert!(g > 90 && g < 160, "expected blended green, got g={g} p={p:#x}");
    }

    #[test]
    fn untextured_intensity_with_offset_bit_uses_32b_header() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);
        // vol=0, col=2, tex=0, off=1 (0x8000_0024): 32-byte Polygon Type 1 header.
        let one = 1.0f32.to_bits();
        let packets = vec![
            pack_pkt([0x8000_0024, 0xE000_0000, 0, 0, one, one, 0, 0]),
            pack_pkt([0xE000_0000, 0.0f32.to_bits(), 0.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, one, 0]),
            pack_pkt([0xE000_0000, 64.0f32.to_bits(), 0.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, one, 0]),
            pack_pkt([0xF000_0000, 0.0f32.to_bits(), 64.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, one, 0]),
            pack_pkt([0; 8]),
        ];
        let stats = render_frame(&mut mem, &packets);
        assert_eq!(stats.polys, 1);
        assert_eq!(stats.tris, 1);
        assert_eq!(stats.bad_params, 0);
    }

    #[test]
    fn extract_scene_builds_gpu_vertices_and_batches_matching_stats() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);
        let packets = vec![
            pack_pkt([0x8080_0000, 0xE000_0000, 0x0000_0000, 0, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 10.0f32.to_bits(), 10.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xE000_0000, 90.0f32.to_bits(), 10.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xF000_0000, 10.0f32.to_bits(), 90.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0; 8]),
        ];
        let scene = extract_scene(&mut mem, &packets, 42);
        assert_eq!(scene.scene_id, 42);
        assert_eq!(scene.width, 640);
        assert_eq!(scene.height, 480);
        assert_eq!(scene.stats.polys, 1);
        assert_eq!(scene.stats.tris, 1);
        assert_eq!(scene.batches.len(), 1);
        assert_eq!(scene.batches[0].start, 0);
        assert_eq!(scene.batches[0].count, 3);
        assert_eq!(scene.vertices.len(), 3);
        assert!((scene.vertices[0].base[0] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn extract_scene_reuses_decoded_texture_until_vram_page_is_written() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);
        // Linear non-twiddled RGB565 8x8 texture at VRAM offset 0x000000.
        let tcw = (1 << 27) | (1 << 26); // fmt=1 (RGB565), scan-order
        let tsp = 0u32; // 8x8
        mem.write16(0xA400_0000, 0xF800); // pure red pixel
        let packets = vec![
            pack_pkt([0x8080_0008, 0xE000_0000, tsp, tcw, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 0.0f32.to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_FFFF, 0]),
            pack_pkt([0xE000_0000, 64.0f32.to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_FFFF, 0]),
            pack_pkt([0xF000_0000, 0.0f32.to_bits(), 64.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_FFFF, 0]),
            pack_pkt([0; 8]),
        ];
        let s1 = extract_scene(&mut mem, &packets, 1);
        let s2 = extract_scene(&mut mem, &packets, 2);
        let (&k, t1) = s1.textures.iter().next().unwrap();
        let t2 = s2.textures.get(&k).unwrap();
        assert!(std::sync::Arc::ptr_eq(t1, t2), "unchanged VRAM must reuse cached Arc<GpuTexture>");
        assert!(t1.rgba[0] > 240 && t1.rgba[2] < 15);

        // Overwrite pixel 0 with pure blue; cache must invalidate and re-decode.
        mem.write16(0xA400_0000, 0x001F);
        let s3 = extract_scene(&mut mem, &packets, 3);
        let t3 = s3.textures.get(&k).unwrap();
        assert!(!std::sync::Arc::ptr_eq(t1, t3), "VRAM write must invalidate cached Arc<GpuTexture>");
        assert!(t3.rgba[0] < 15 && t3.rgba[2] > 240, "expected updated blue pixel, got {:?}", &t3.rgba[..4]);
    }
}
