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

