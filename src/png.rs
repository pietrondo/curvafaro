//! Scrittore PNG minimale: niente dipendenze, blocchi deflate "stored".

use std::fs::File;
use std::io::{BufWriter, Write};

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut impl Write, kind: &[u8; 4], body: &[u8]) -> std::io::Result<()> {
    out.write_all(&(body.len() as u32).to_be_bytes())?;
    let mut head = Vec::with_capacity(4 + body.len());
    head.extend_from_slice(kind);
    head.extend_from_slice(body);
    out.write_all(&head)?;
    out.write_all(&crc32(&head).to_be_bytes())
}

fn zlib_stored(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut offset = 0usize;
    while offset < raw.len() {
        let take = (raw.len() - offset).min(65535);
        let last = offset + take == raw.len();
        out.push(if last { 1 } else { 0 });
        out.extend_from_slice(&(take as u16).to_le_bytes());
        out.extend_from_slice(&(!(take as u16)).to_le_bytes());
        out.extend_from_slice(&raw[offset..offset + take]);
        offset += take;
    }
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

/// Salva un framebuffer 0x00RRGGBB come PNG RGBA.
pub fn save(path: &str, width: u32, height: u32, pixels: &[u32]) -> std::io::Result<()> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "PNG dimensions overflow"))?;
    if pixels.len() < expected {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "pixel buffer is smaller than width * height",
        ));
    }
    let mut raw = Vec::with_capacity((width as usize * height as usize * 4) + height as usize);
    for y in 0..height as usize {
        raw.push(0); // filtro "none"
        let row = &pixels[y * width as usize..(y + 1) * width as usize];
        for &p in row {
            raw.push(((p >> 16) & 0xFF) as u8);
            raw.push(((p >> 8) & 0xFF) as u8);
            raw.push((p & 0xFF) as u8);
            raw.push(0xFF);
        }
    }
    let file = File::create(path)?;
    let mut out = BufWriter::new(file);
    out.write_all(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])?;
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr)?;
    chunk(&mut out, b"IDAT", &zlib_stored(&raw))?;
    chunk(&mut out, b"IEND", &[])?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::save;

    #[test]
    fn short_pixel_buffer_is_rejected_without_creating_a_file() {
        let path = std::env::temp_dir().join(format!("curvafaro-png-short-{}.png", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let result = save(path.to_str().unwrap(), 2, 2, &[0u32; 3]);
        assert!(result.is_err());
        assert!(!path.exists());
    }
}
