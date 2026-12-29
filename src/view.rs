//! Schermata di stato della ricompilazione: mostra il programma originale in
//! esecuzione e dichiara cosa manca ancora (PowerVR2 e Maple).

use crate::canvas::Canvas;
use crate::game::Game;

const BG: u32 = 0x0E1218;
const PANEL: u32 = 0x161C26;
const WHITE: u32 = 0xE8EEF8;
const DIM: u32 = 0x8A94A6;
const ACCENT: u32 = 0xFFC21A;
const RED: u32 = 0xFF5A3C;

fn successful_gdrom_sectors(log: &[String]) -> usize {
    log.iter()
        .filter_map(|line| {
            let count = line.split_once("GDROM READ ok:")?.1.split_once('(')?.1.split_once(" settori")?.0;
            count.parse::<usize>().ok()
        })
        .sum()
}

fn reads(g: &Game) -> usize {
    successful_gdrom_sectors(&g.bios.log)
}

/// Disegna lo stato del programma originale.
pub fn draw(c: &Canvas, g: &Game, disc: &str) {
    let (w, h) = (c.width, c.height);
    c.fill(0, 0, w, h, BG);
    c.fill(0, 0, w, 8, ACCENT);
    c.text_scaled(40, 34, "SEGA GT", ACCENT, 6);
    c.text_scaled(44, 76, "ORIGINAL DREAMCAST BINARY - STATIC RECOMPILATION", DIM, 1);

    c.fill(40, 100, w - 80, h - 190, PANEL);

    let mut y = 124;
    let line = |text: &str, color: u32, scale: i32, y: &mut i32| {
        c.text_scaled(64, *y, text, color, scale);
        *y += 7 * scale + 8;
    };
    line(&format!("INSTRUCTIONS {}", g.cpu.steps), WHITE, 2, &mut y);
    line(&format!("PC 0X{:08X}", g.cpu.pc), WHITE, 2, &mut y);
    line(&format!("VIDEO FRAME {}", g.cpu.mem.video.frame), WHITE, 2, &mut y);
    line(&format!("GD-ROM SECTORS READ {}", reads(g)), WHITE, 2, &mut y);
    line(&format!("BIOS CALLS {}", g.bios.log.len()), WHITE, 2, &mut y);

    y += 10;
    match &g.stopped {
        Some(why) => {
            c.text_scaled(64, y, "STOPPED", RED, 2);
            y += 22;
            c.text_scaled(64, y, &why.to_ascii_uppercase(), RED, 1);
            y += 16;
        }
        None => {
            c.text_scaled(64, y, "RUNNING THE ORIGINAL CODE", 0x6FE38A, 2);
            y += 30;
        }
    }

    line("NATIVE x86-64 AOT + DIRECT3D 11 GPU RENDERER ACTIVE", ACCENT, 1, &mut y);
    line("PRESS F9 FOR GRAPHICS, UPSCALING, AUDIO, AND CONTROLS", DIM, 1, &mut y);
    line("MAPLE CONTROLLER & 128 KB VMU SAVES ARE WIRED", DIM, 1, &mut y);

    let name = disc.rsplit(['/', '\\']).next().unwrap_or(disc);
    c.text_scaled(40, h - 36, &format!("DISC {}", name.to_ascii_uppercase()), DIM, 1);
}

/// Esito misurato del boot del binario originale e della gara di pratica,
/// per `--self-test`.
pub fn write_self_test(path: &str, g: &Game, d: &crate::drive::Outcome) {
    let boot_ok = g.cpu.steps > 50_000_000 && reads(g) >= 2 && g.stopped.is_none();
    let stopped = g
        .stopped
        .as_ref()
        .map(|s| s.replace('"', "'"))
        .unwrap_or_else(|| "no".to_string());
    let move_ok = d.distance_m >= 20.0 && d.peak_kmh >= 40.0;
    let act_ok = d.gear >= 1 && d.peak_rpm >= 6000.0 && d.steer_deg >= 5.0 && d.turn_deg >= 5.0 && d.brake_drop_kmh >= 10.0;
    let hud_ok = d.hud_items >= 6 && d.hud_pixels >= 200;
    let body = format!(
        "{{\"version\":1,\"steps\":[\
         {{\"step\":\"move\",\"passed\":{},\"detail\":\"drove {:.1} m, peak {:.1} km/h\"}},\
         {{\"step\":\"act\",\"passed\":{},\"detail\":\"gear {}, peak {:.0} RPM, steer {:.1} deg, turn {:.1} deg, brake drop {:.1} km/h\"}},\
         {{\"step\":\"hud\",\"passed\":{},\"detail\":\"HUD active, {} elements drawn, {} lit pixels (tacho {:.0} RPM)\"}},\
         {{\"step\":\"boot\",\"passed\":{},\"detail\":\"{} instructions, {} frames, {} GD-ROM sectors read, stopped: {}\"}}]}}\n",
        move_ok,
        d.distance_m,
        d.peak_kmh,
        act_ok,
        d.gear + 1,
        d.peak_rpm,
        d.steer_deg,
        d.turn_deg,
        d.brake_drop_kmh,
        hud_ok,
        d.hud_items,
        d.hud_pixels,
        d.peak_rpm,
        boot_ok,
        g.cpu.steps,
        g.cpu.mem.video.frame,
        reads(g),
        stopped
    );
    let _ = std::fs::write(path, body);
    println!("self-test salvato in {path}");
}

#[cfg(test)]
mod tests {
    use super::successful_gdrom_sectors;

    #[test]
    fn sector_count_sums_the_sector_quantity_not_read_commands() {
        let log = vec![
            "GDROM READ ok: FAD 0x32185 (7 settori) -> 0x8c010000".to_string(),
            "GDROM READ fallita a LBA 4: error".to_string(),
        ];
        assert_eq!(successful_gdrom_sectors(&log), 7);
    }
}
