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
}
