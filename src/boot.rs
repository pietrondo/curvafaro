//! Diagnostica di avvio: esegue il gioco e stampa lo stato utile a capire
//! dove si ferma il boot.

use crate::game;
use crate::verify;

/// Stampa la RAM a partire da un indirizzo, 16 byte per riga.
fn dump_ram(g: &mut game::Game, addr: u32, len: u32) {
    println!("RAM da 0x{addr:08x} per {len} byte:");
    let mut a = addr;
    let end = addr.wrapping_add(len);
    while a < end {
        let mut row = format!("  0x{a:08x}:");
        for i in 0..16 {
            let v = g.cpu.mem.read8(a.wrapping_add(i));
            row.push_str(&format!(" {v:02x}"));
        }
        println!("{row}");
        a = a.wrapping_add(16);
    }
}

/// Avvio diagnostico: esegue e stampa tutto quello che serve sapere.
pub fn diagnostic(
    disc_path: &str,
    max_steps: u64,
    watch: Option<u32>,
    dump: Option<(u32, u32)>,
    native: bool,
) {
    if let Ok(program) = verify::load(disc_path) {
        println!("copia: {} ({})", program.revision, program.sha256);
        verify::check_module(&program);
    }
    let mut g = match game::Game::boot(disc_path) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    g.watch = watch;
    if native {
        g.run_native(max_steps);
    } else {
        g.run(max_steps);
    }
    for line in g.status_lines() {
        println!("{line}");
    }
    if let Some(a) = watch {
        println!("scritture su 0x{a:08x} ({}):", g.watch_hits.len());
        for (pc, value) in &g.watch_hits {
            println!("  da 0x{pc:08x} valore 0x{value:08x}");
        }
    }
    if let Some((a, len)) = dump {
        dump_ram(&mut g, a, len);
    }
    print!("registri:");
    for i in 0..16 {
        print!(" r{i}=0x{:08x}", g.cpu.r[i]);
    }
    println!("\nPR=0x{:08x} SR=0x{:08x} VBR=0x{:08x}", g.cpu.pr, g.cpu.sr, g.cpu.vbr);
    println!("accessi non emulati per pagina:");
    for (page, count) in g.cpu.mem.top_unmapped(12) {
        println!("  0x{page:08x}: {count}");
    }
    println!("dettaglio dei primi accessi non emulati:");
    for (addr, write, value) in g.cpu.mem.unmapped_log.iter().take(12) {
        println!(
            "  {} 0x{addr:08x} {}",
            if *write { "scrittura" } else { "lettura  " },
            if *write { format!("valore 0x{value:08x}") } else { String::new() }
        );
    }
    if !g.bios.log.is_empty() {
        println!("registro del BIOS ({} voci):", g.bios.log.len());
        for line in g.bios.log.iter().take(30) {
            println!("  {line}");
        }
    }
    if !g.cpu.mem.holly_stats.is_empty() {
        println!("registri Holly toccati ({}):", g.cpu.mem.holly_stats.len());
        for (addr, (count, value, write)) in &g.cpu.mem.holly_stats {
            println!(
                "  0x{addr:08x}  {count:>8} volte  {}",
                if *write { format!("ultimo valore 0x{value:08x}") } else { "solo letture".to_string() }
            );
        }
    }
}
