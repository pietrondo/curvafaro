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

/// FB_R_CTRL: il bit 0 abilita la lettura del frame buffer, i bit 3-2
/// indicano il formato del pixel (Sega PCW 8.4.2, FB_R_CTRL).
const DISPLAY_ENABLE: u32 = 1;
const DEPTH_SHIFT: u32 = 2;

/// L'indirizzo del framebuffer e' espresso in byte: i bit 1-0 del registro
/// FB_R_SOF1 sono riservati, quindi l'indirizzo e' allineato a 32 bit.
/// Il gioco scrive 0x200000 e 0x600000: i due buffer a 4 MB di distanza
/// nelle 8 MB di VRAM (Sega PCW 8.4.2, FB_R_SOF1/FB_W_SOF1).
const FB_UNIT: usize = 1;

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
    let modulus = ((size >> 20) & 0x3FF) as usize;
    let stride_bytes = (words + modulus.saturating_sub(1)) * 4;
    let base = (reg(mem, FB_DISPLAY_ADDR1) & 0xFFFF_FFFC) as usize * FB_UNIT;
    let format = (cfg >> DEPTH_SHIFT) & 3;
    let sixteen = format < 2;
    let width = if sixteen { words * 2 } else { words };
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let row_base = base + y * stride_bytes;
        for w in 0..words {
            let off = crate::dc::mem::vram32_offset((row_base + w * 4) as u32);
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
#[cfg(test)]
mod tests {
    use super::display_frame;
    use crate::dc::mem::Memory;

    /// L'indirizzo del framebuffer e' in byte e allineato a 32 bit: il gioco
    /// scrive 0x200000 e 0x600000 (i due buffer a 4 MB di distanza nelle 8 MB
    /// di VRAM). Leggendo l'indirizzo come parole da 32 bit si punterebbe
    /// fuori dalla VRAM e il frame risulterebbe nero.
    #[test]
    fn il_framebuffer_si_lette_all_indirizzo_del_guest() {
        let mut mem = Memory::new();
        mem.write32(0xA05F_8044, 0x0000_0005); // enable + RGB565
        mem.write32(0xA05F_8050, 0x0020_0000); // indirizzo in byte
        mem.write32(0xA05F_805C, 0x0007_7D3F); // 640x480
        mem.write32(0xA500_0000 + 0x0020_0000, 0xF800_001F);

        let frame = display_frame(&mem).expect("framebuffer attivo");
        assert_eq!((frame.width, frame.height), (640, 480));
        assert_eq!(frame.pixels[0], 0x0000_00FF);
        assert_eq!(frame.pixels[1], 0x00FF_0000);
    }
}

