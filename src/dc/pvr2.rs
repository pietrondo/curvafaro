//! Lettura del framebuffer mostrato dal PVR2: la via 2D, dalla VRAM allo
//! schermo. E' anche la base della via 3D, perche' l'ISP/TSP scrivono lo
//! stesso framebuffer che il blocco display poi legge.
//!
//! Registri (riferimento hardware Dreamcast, sezione PVR core):
//! 0xA05F8044 FB_DISPLAY_CFG, 0xA05F8050 FB_DISPLAY_ADDR1,
//! 0xA05F805C FB_DISPLAY_SIZE ([19:10] altezza-1, [9:0] larghezza in parole
//! da 32 bit-1).

use crate::dc::mem::Memory;

/// Frame presentato, in pixel 0x00RRGGBB.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

const FB_DISPLAY_CFG: u32 = 0xA05F_8044;
const FB_DISPLAY_ADDR1: u32 = 0xA05F_8050;
const FB_DISPLAY_SIZE: u32 = 0xA05F_805C;

/// FB_DISPLAY_CFG bit 23: display attivo.
const DISPLAY_ENABLE: u32 = 1 << 23;

/// L'indirizzo del framebuffer e' espresso in parole da 32 bit.
const FB_UNIT: usize = 4;

fn reg(mem: &Memory, addr: u32) -> u32 {
    mem.regs.get(&addr).copied().unwrap_or(0)
}

/// Scala un canale a 5 bit su 8 bit.
fn five(v: u32) -> u32 {
    (v << 3) | (v >> 2)
}

/// Converte un pixel del framebuffer in 0x00RRGGBB.
///Formato: 0 ARGB1555, 1 RGB565, 2 ARGB8888, 3 RGB888.
fn pixel(format: u32, c: u32) -> u32 {
    match format {
        0 => {
            let r = five((c >> 10) & 0x1F);
            let g = five((c >> 5) & 0x1F);
            let b = five(c & 0x1F);
            (r << 16) | (g << 8) | b
        }
        1 => {
            let r = five((c >> 11) & 0x1F);
            let g = ((c >> 5) & 0x3F) << 2;
            let b = five(c & 0x1F);
            (r << 16) | (g << 8) | b
        }
        _ => {
            let r = (c >> 16) & 0xFF;
            let g = (c >> 8) & 0xFF;
            let b = c & 0xFF;
            (r << 16) | (g << 8) | b
        }
    }
}

/// Legge il framebuffer visualizzato e lo converte in pixel 0x00RRGGBB.
pub fn display_frame(mem: &Memory) -> Option<Frame> {
    let cfg = reg(mem, FB_DISPLAY_CFG);
    if cfg & DISPLAY_ENABLE == 0 {
        return None;
    }
    let size = reg(mem, FB_DISPLAY_SIZE);
    let words = ((size & 0x3FF) + 1) as usize;
    let height = (((size >> 10) & 0x3FF) + 1) as usize;
    let base = reg(mem, FB_DISPLAY_ADDR1) as usize * FB_UNIT;
    let format = cfg & 3;
    let sixteen = format < 2;
    let width = if sixteen { words * 2 } else { words };
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for w in 0..words {
            let off = base + (y * words + w) * 4;
            let word = if off + 4 <= mem.vram.len() {
                u32::from_le_bytes([
                    mem.vram[off],
                    mem.vram[off + 1],
                    mem.vram[off + 2],
                    mem.vram[off + 3],
                ])
            } else {
                0
            };
            if sixteen {
                pixels.push(pixel(format, word & 0xFFFF));
                pixels.push(pixel(format, word >> 16));
            } else {
                pixels.push(pixel(format, word));
            }
        }
    }
    Some(Frame {
        width: width as u32,
        height: height as u32,
        pixels,
    })
}
