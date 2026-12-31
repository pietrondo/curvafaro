//! Tela di disegno: un bitmap in memoria su cui si disegna con GDI, da cui
//! si ricavano sia l'immagine mostrata a finestra sia il PNG dello screenshot.

use crate::win::Hdc;
use std::ffi::c_void;

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 3],
}

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

const DIB_RGB_COLORS: u32 = 0;
const TRANSPARENT: i32 = 1;
const DEFAULT_GUI_FONT: i32 = 17;
const SOLID_BRUSH: i32 = 0;

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: Hdc) -> Hdc;
    fn CreateDIBSection(
        dc: Hdc,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    fn SelectObject(dc: Hdc, obj: *mut c_void) -> *mut c_void;
    fn DeleteObject(obj: *mut c_void) -> i32;
    fn DeleteDC(dc: Hdc) -> i32;
    fn SetBkMode(dc: Hdc, mode: i32) -> i32;
    fn SetTextColor(dc: Hdc, color: u32) -> u32;
    fn TextOutW(dc: Hdc, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    fn GetStockObject(index: i32) -> *mut c_void;
    fn CreateSolidBrush(color: u32) -> *mut c_void;
    fn FillRect(dc: Hdc, rect: *const Rect, brush: *mut c_void) -> i32;
}

#[inline]
fn colorref(c: u32) -> u32 {
    ((c & 0xFF) << 16) | (c & 0x00FF_00) | ((c >> 16) & 0xFF)
}

pub struct Canvas {
    dc: Hdc,
    bitmap: *mut c_void,
    bits: *mut u32,
    pub width: i32,
    pub height: i32,
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Option<Canvas> {
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let info = BitmapInfo {
                header: BitmapInfoHeader {
                    bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    bi_width: width,
                    bi_height: -height, // dall'alto in basso
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: 0,
                    bi_size_image: 0,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                },
                colors: [0; 3],
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT);
            Some(Canvas { dc, bitmap, bits: bits as *mut u32, width, height })
        }
    }

    pub fn fill(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            let rect = Rect { left: x, top: y, right: x + w, bottom: y + h };
            FillRect(self.dc, &rect, brush);
            DeleteObject(brush);
        }
    }

    pub fn text(&self, x: i32, y: i32, s: &str, color: u32) {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            SetTextColor(self.dc, colorref(color));
            TextOutW(self.dc, x, y, wide.as_ptr(), wide.len() as i32);
        }
    }


    /// Copia un framebuffer 0x00RRGGBB nel bitmap, riga per riga.
    pub fn blit(&self, pixels: &[u32], width: i32, height: i32, x: i32, y: i32) {
        for row in 0..height {
            let dst_y = y + row;
            if dst_y < 0 || dst_y >= self.height {
                continue;
            }
            for col in 0..width {
                let dst_x = x + col;
                let src = (row as usize) * (width as usize) + col as usize;
                if dst_x < 0 || dst_x >= self.width || src >= pixels.len() {
                    continue;
                }
                let offset = (dst_y as usize * self.width as usize + dst_x as usize) * 4;
                unsafe {
                    std::ptr::write_unaligned(self.bits.add(offset), pixels[src] & 0x00FF_FFFF);
                }
            }
        }
    }

    /// I pixel del bitmap, in formato 0x00RRGGBB, riga per riga dall'alto.
    pub fn pixels(&self) -> Vec<u32> {
        let n = (self.width * self.height) as usize;
        let mut out = vec![0u32; n];
        unsafe {
            std::ptr::copy_nonoverlapping(self.bits, out.as_mut_ptr(), n);
        }
        out
    }

    /// Direct mutable access to the bitmap pixels (row-major 0x00RRGGBB).
    pub fn with_pixels_mut(&mut self, f: impl FnOnce(&mut [u32])) {
        let n = (self.width * self.height) as usize;
        unsafe {
            let slice = std::slice::from_raw_parts_mut(self.bits, n);
            f(slice);
        }
    }

    #[inline]
    pub fn put(&self, x: i32, y: i32, color: u32) {
        if x >= 0 && y >= 0 && x < self.width && y < self.height {
            unsafe {
                *self.bits.add((y * self.width + x) as usize) = color;
            }
        }
    }

    /// Segmento con spessore in pixel.
    pub fn line(&self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32, width: i32) {
        let dx = (x1 - x0).abs();
        let dy = (y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx - dy;
        let (mut x, mut y) = (x0, y0);
        let r = width.max(1) / 2;
        loop {
            for oy in -r..=r {
                for ox in -r..=r {
                    self.put(x + ox, y + oy, color);
                }
            }
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 > -dy {
                err -= dy;
                x += sx;
            }
            if e2 < dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Triangolo pieno (scanline).
    pub fn tri(&self, p0: (i32, i32), p1: (i32, i32), p2: (i32, i32), color: u32) {
        let mut v = [p0, p1, p2];
        v.sort_by_key(|p| p.1);
        let (a, b, c) = (v[0], v[1], v[2]);
        let edge = |p: (i32, i32), q: (i32, i32), y: i32| -> i32 {
            if q.1 == p.1 {
                p.0
            } else {
                p.0 + (q.0 - p.0) * (y - p.1) / (q.1 - p.1)
            }
        };
        for y in a.1..=c.1 {
            let xl = if y < b.1 { edge(a, b, y) } else { edge(a, c, y) };
            let xr = if y < b.1 { edge(a, c, y) } else { edge(b, c, y) };
            let (x0, x1) = if xl <= xr { (xl, xr) } else { (xr, xl) };
            for x in x0..=x1 {
                self.put(x, y, color);
            }
        }
    }

    /// Testo con il font 3x5, ingrandito di `scale`.
    pub fn text_scaled(&self, x: i32, y: i32, s: &str, color: u32, scale: i32) {
        let mut cx = x;
        for ch in s.chars() {
            if let Some(pattern) = crate::font::glyph(ch) {
                for (row, line) in pattern.split('/').enumerate() {
                    for (col, bit) in line.chars().enumerate() {
                        if bit == '#' {
                            let px = cx + col as i32 * scale;
                            let py = y + row as i32 * scale;
                            for oy in 0..scale {
                                for ox in 0..scale {
                                    self.put(px + ox, py + oy, color);
                                }
                            }
                        }
                    }
                }
            }
            cx += 4 * scale;
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
