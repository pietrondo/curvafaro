//! Tela di disegno software per i sistemi senza GDI (Linux e gli altri Unix).
//!
//! Il framebuffer e' un vettore di pixel 0x00RRGGBB: `--screenshot` lo salva
//! come PNG identico a quello che la finestra mostrerebbe. Il testo usa un
//! font 3x5 incorporato (solo maiuscole, cifre e pochi segni), cosi' non serve
//! nessuna libreria esterna.

use std::cell::RefCell;

pub struct Canvas {
    pub width: i32,
    pub height: i32,
    buf: RefCell<Vec<u32>>,
}

/// Glifo 3x5: cinque righe separate da `/`, `#` acceso e `.` spento.
fn glyph(c: char) -> Option<&'static str> {
    Some(match c.to_ascii_uppercase() {
        'A' => ".#./#.#/###/#.#/#.#",
        'B' => "##./#.#/##./#.#/##.",
        'C' => ".##/#../#../#../.##",
        'D' => "##./#.#/#.#/#.#/##.",
        'E' => "###/#../##./#../###",
        'F' => "###/#../##./#../#..",
        'G' => ".##/#../#.#/#.#/.##",
        'H' => "#.#/#.#/###/#.#/#.#",
        'I' => "###/.#./.#./.#./###",
        'J' => "..#/..#/..#/#.#/.#.",
        'K' => "#.#/#.#/##./#.#/#.#",
        'L' => "#../#../#../#../###",
        'M' => "#.#/###/###/#.#/#.#",
        'N' => "##./#.#/#.#/#.#/#.#",
        'O' => ".#./#.#/#.#/#.#/.#.",
        'P' => "##./#.#/##./#../#..",
        'Q' => ".#./#.#/#.#/##./.##",
        'R' => "##./#.#/##./#.#/#.#",
        'S' => ".##/#../.#./..#/##.",
        'T' => "###/.#./.#./.#./.#.",
        'U' => "#.#/#.#/#.#/#.#/###",
        'V' => "#.#/#.#/#.#/#.#/.#.",
        'W' => "#.#/#.#/###/###/#.#",
        'X' => "#.#/#.#/.#./#.#/#.#",
        'Y' => "#.#/#.#/.#./.#./.#.",
        'Z' => "###/..#/.#./#../###",
        '0' => "###/#.#/#.#/#.#/###",
        '1' => ".#./##./.#./.#./###",
        '2' => "##./..#/.#./#../###",
        '3' => "##./..#/.#./..#/##.",
        '4' => "#.#/#.#/###/..#/..#",
        '5' => "###/#../##./..#/##.",
        '6' => ".##/#../##./#.#/.#.",
        '7' => "###/..#/.#./.#./.#.",
        '8' => ".#./#.#/.#./#.#/.#.",
        '9' => ".#./#.#/.##/..#/##.",
        '.' => ".../.../.../.../.#.",
        ',' => ".../.../.../.#./#..",
        ':' => ".../.#./.../.#./...",
        '-' => ".../.../###/.../...",
        '/' => "..#/..#/.#./#../#..",
        '(' => ".##/#../#../#../.##",
        ')' => "##./..#/..#/..#/##.",
        '[' => "###/#../#../#../###",
        ']' => "###/..#/..#/..#/###",
        '%' => "#.#/..#/.#./#../#.#",
        '_' => ".../.../.../.../###",
        '!' => ".#./.#./.#./.../.#.",
        '?' => "##./..#/.#./.../.#.",
        '+' => ".../.#./###/.#./...",
        '=' => ".../###/.../###/...",
        '>' => "#../.#./..#/.#./#..",
        '<' => "..#/.#./#../.#./..#",
        '*' => ".../#.#/.#./#.#/...",
        '#' => "#.#/###/#.#/###/#.#",
        '\'' => ".#./.#./.../.../...",
        '"' => "#.#/#.#/.../.../...",
        _ => return None,
    })
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Option<Canvas> {
        if width <= 0 || height <= 0 {
            return None;
        }
        Some(Canvas { width, height, buf: RefCell::new(vec![0u32; (width * height) as usize]) })
    }

    pub fn fill(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let mut buf = self.buf.borrow_mut();
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        for yy in y0..y1 {
            let row = (yy * self.width) as usize;
            for xx in x0..x1 {
                buf[row + xx as usize] = color;
            }
        }
    }

    pub fn text(&self, x: i32, y: i32, s: &str, color: u32) {
        const SCALE: i32 = 3;
        let mut cx = x;
        for ch in s.chars() {
            if ch != ' ' {
                if let Some(pattern) = glyph(ch) {
                    for (row, line) in pattern.split('/').enumerate() {
                        for (col, bit) in line.chars().enumerate() {
                            if bit == '#' {
                                self.fill(
                                    cx + col as i32 * SCALE,
                                    y + row as i32 * SCALE,
                                    SCALE,
                                    SCALE,
                                    color,
                                );
                            }
                        }
                    }
                }
            }
            cx += 4 * SCALE;
        }
    }

    pub fn pixels(&self) -> Vec<u32> {
        self.buf.borrow().clone()
    }

    pub fn with_pixels_mut(&mut self, f: impl FnOnce(&mut [u32])) {
        let mut buf = self.buf.borrow_mut();
        f(&mut buf);
    }

    pub fn blit(&self, pixels: &[u32], width: i32, height: i32, x: i32, y: i32) {
        let mut buf = self.buf.borrow_mut();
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
                buf[dst_y as usize * self.width as usize + dst_x as usize] =
                    pixels[src] & 0x00FF_FFFF;
            }
        }
    }

    #[inline]
    pub fn put(&self, x: i32, y: i32, color: u32) {
        if x >= 0 && y >= 0 && x < self.width && y < self.height {
            self.buf.borrow_mut()[(y * self.width + x) as usize] = color;
        }
    }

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

    pub fn text_scaled(&self, x: i32, y: i32, s: &str, color: u32, scale: i32) {
        let mut cx = x;
        for ch in s.chars() {
            if let Some(pattern) = glyph(ch) {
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
