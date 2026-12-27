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

/// Questo percorso è senza finestra: una richiesta di rendering non è un fotogramma.
fn video_evidence(
    ta_dma: u64,
    ta_packets: usize,
    start_render_written: bool,
    frame: Option<(u32, u32)>,
) -> String {
    let presented = match frame {
        Some((w, h)) => format!("original_frame=presented {w}x{h}"),
        None => "original_frame=not_presented".to_owned(),
    };
    format!(
        "boot video: ta_dma={ta_dma} ta_packets={ta_packets} \
         start_render_written={start_render_written} {presented}"
    )
}

/// Avvio diagnostico: esegue e stampa tutto quello che serve sapere.
pub fn diagnostic(
    disc_path: &str,
    max_steps: u64,
    watch: Option<u32>,
    dump: Option<(u32, u32)>,
    native: bool,
    hw: bool,
    bp: Option<u32>,
    start: bool,
    buttons: u16,
    start_after: &[u64],
    frame_path: Option<&str>,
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
    g.cpu.mem.hw_trace = hw;
    g.hotspot = hw;
    g.break_at = bp;
    let mut pad = buttons;
    if start {
        pad |= 0x08;
    }
    g.cpu.mem.pad.buttons |= pad;
    let run_chunk = |game: &mut game::Game, chunk: u64| {
        if native {
            game.run_native(chunk);
        } else {
            game.run(chunk);
        }
    };
    if !start_after.is_empty() {
        let mut sorted = start_after.to_vec();
        sorted.sort_unstable();
        let mut done = 0u64;
        for at in sorted {
            if g.stopped.is_some() || done >= max_steps {
                break;
            }
            let target = at.min(max_steps);
            if target > done {
                run_chunk(&mut g, target - done);
                done = target;
            }
            if done < max_steps && g.stopped.is_none() {
                let pulse = 15_000_000u64.min(max_steps - done);
                g.cpu.mem.pad.buttons |= 0x08;
                run_chunk(&mut g, pulse);
                g.cpu.mem.pad.buttons &= !0x08;
                done += pulse;
            }
        }
        if done < max_steps && g.stopped.is_none() {
            run_chunk(&mut g, max_steps - done);
        }
    } else {
        run_chunk(&mut g, max_steps);
    }
    for line in g.status_lines() {
        println!("{line}");
    }
    println!(
        "GDROM reads={} sectors={} cmds={:?} r7={:?} | aica_irq={} istext=0x{:x} maple_dma={}",
        g.bios.gdrom_reads,
        g.bios.gdrom_sectors,
        g.bios.gdrom_cmd_counts,
        g.bios.gdrom_r7_counts,
        g.cpu.mem.aica_irq_count,
        g.cpu.mem.istext,
        g.cpu.mem.maple_dma_count,
    );
    match (frame_path, &g.frame) {
        (Some(path), Some(f)) => match crate::png::save(path, f.width, f.height, &f.pixels) {
            Ok(()) => println!("frame salvato in {path} ({}x{})", f.width, f.height),
            Err(e) => eprintln!("frame non salvato: {e}"),
        },
        (Some(_), None) => println!("nessun frame del guest da salvare"),
        (None, _) => {}
    }
    println!(
        "{}",
        video_evidence(
            g.cpu.mem.ta_dma_count,
            g.cpu.mem.ta_fifo.len(),
            g.cpu.mem.startrender_write.is_some(),
            g.frame.as_ref().map(|f| (f.width, f.height)),
        )
    );
    println!(
        "CH2 texture DMA: count={} bytes={} | SQ flushes={} | YUV dma={} cnt={} | AICA key_ons={}",
        g.cpu.mem.ta_tex_dma_count,
        g.cpu.mem.ta_tex_bytes,
        g.cpu.mem.sq_flush_count,
        g.cpu.mem.ta_yuv_dma_count,
        g.cpu.mem.yuv_tex_cnt,
        g.cpu.mem.aica_regs.key_ons
    );
    let rs = g.cpu.mem.last_render_stats;
    println!(
        "PVR2 render: count={} last={{polys={} sprites={} tris={} culled={} textures={} bad={}}}",
        g.cpu.mem.render_count, rs.polys, rs.sprites, rs.tris, rs.culled, rs.textures, rs.bad_params
    );
    // Configurazione del display e del render scritta dal guest: serve a
    // capire se l'indirizzo del framebuffer e' letto con l'unita' giusta.
    for (addr, value) in g.cpu.mem.pvr_writes.iter().filter(|(a, _)| {
        (0x005F_8040..=0x005F_8070).contains(a)
    }) {
        println!("  PVR 0x{addr:08x} = 0x{value:08x}");
    }
    // Dove il guest ha scritto davvero in VRAM: l'unita' dell'indirizzo del
    // framebuffer e' quella che mette queste scritture dentro l'immagine.
    // Un blocco da 64 KB con molti byte non nulli e' un'immagine, non una
    // tabella: il framebuffer del guest e' il blocco piu' denso.
    let block = 64 * 1024usize;
    let mut best = (0usize, 0usize);
    for (index, chunk) in g.cpu.mem.vram.chunks(block).enumerate() {
        let filled = chunk.iter().filter(|b| **b != 0).count();
        if filled > best.1 {
            best = (index * block, filled);
        }
        if filled > 1000 {
            println!(
                "  VRAM 0x{:06x}: {} byte non nulli su {}",
                index * block,
                filled,
                chunk.len()
            );
        }
    }
    println!(
        "  VRAM piu' denso: 0x{:06x} ({} byte non nulli)",
        best.0, best.1
    );
    // Stessa misura sulla wave memory dell'AICA: dice se il guest sta
    // trasmettendo audio all'AICA (e su quale area).
    let mut best_aica = (0usize, 0usize);
    for (index, chunk) in g.cpu.mem.aica.chunks(block).enumerate() {
        let filled = chunk.iter().filter(|b| **b != 0).count();
        if filled > best_aica.1 {
            best_aica = (index * block, filled);
        }
    }
    println!(
        "  AICA piu' densa: 0x{:06x} ({} byte non nulli su {})",
        best_aica.0,
        best_aica.1,
        g.cpu.mem.aica.len()
    );
    if let Some(a) = watch {
        println!("scritture su 0x{a:08x} ({}):", g.watch_hits.len());
        for (pc, value, pr) in &g.watch_hits {
            println!(
                "  PC osservato 0x{pc:08x} valore 0x{value:08x} PR osservato 0x{pr:08x} callsite JSR candidato 0x{:08x} (in AOT PC=inizio blocco e PR=fine blocco)",
                pr.wrapping_sub(4)
            );
        }
    }
    if let Some((a, len)) = dump {
        dump_ram(&mut g, a, len);
        println!("disassemblaggio RAM da 0x{a:08x}:");
        let mut addr = a;
        let end = a.wrapping_add(len);
        while addr < end {
            let w = g.cpu.mem.read16(addr);
            let i = crate::sh4::decode(w, addr);
            let extra = match i.op {
                crate::sh4::Op::MovLLoadPc | crate::sh4::Op::MovA => {
                    format!("  -> @0x{:08x} = 0x{:08x}", i.d, g.cpu.mem.read32(i.d as u32))
                }
                crate::sh4::Op::Bra | crate::sh4::Op::Bsr | crate::sh4::Op::Bt | crate::sh4::Op::Bf
                | crate::sh4::Op::BtS | crate::sh4::Op::BfS => format!("  -> 0x{:08x}", i.d as u32),
                _ => String::new(),
            };
            println!("  0x{addr:08x}: {w:04x}  {:?} n={} m={} d={}{extra}", i.op, i.n, i.m, i.d);
            addr = addr.wrapping_add(2);
        }
    }
    println!(
        "istruzioni non decodificate: {}  campioni: {:?}",
        g.cpu.unknown_insns, g.cpu.unknown_samples
    );
    println!("halfword FPU (SH-4): {}", g.cpu.fpu_half_insns);
    // Dove passa il tempo il guest: i PC piu' campionati.
    let mut hot: Vec<(u32, u64)> = g.cpu.pc_hist.iter().map(|(a, c)| (*a, *c)).collect();
    hot.sort_by(|a, b| b.1.cmp(&a.1));
    let hot_total: u64 = hot.iter().map(|(_, c)| *c).sum();
    println!("PC del guest piu' eseguiti (campione 1/64, {hot_total} campioni):");
    for (addr, count) in hot.iter().take(20) {
        println!("  0x{addr:08x}  {count}");
    }
    println!(
        "contatori: video_iters={} maple_iters={} ta_pkgs={} holly_r={} holly_w={}",
        g.cpu.mem.stat_video_iters,
        g.cpu.mem.stat_maple_iters,
        g.cpu.mem.stat_ta_pkgs,
        g.cpu.mem.stat_hw_reads,
        g.cpu.mem.stat_hw_writes
    );
    // L'ARM7 e l'AICA: quante istruzioni ha eseguito il programma del suono
    // e quanti interrupt sono arrivati al guest.
    println!(
        "ARM7/AICA: istruzioni_arm7={} non_riconosciute={} ultimo_pc=0x{:08x} \
         interrupt_aica={} reset_arm7={}",
        g.arm7.instructions,
        g.arm7.undefined,
        g.arm7.last_pc,
        g.cpu.mem.aica_irq_count,
        g.cpu.mem.aica_regs.arm_resets
    );
    println!(
        "ARM7 stato: pc=0x{:08x} r14=0x{:08x} fiq={} abilitato={} fiq_mascherato={} \
         scieb=0x{:03x} scipd=0x{:03x} mcieb=0x{:03x} mcipd=0x{:03x} interrupt_pendente={}",
        g.arm7.pc,
        g.arm7.r[14],
        g.arm7.fiqs,
        g.arm7.enabled,
        g.arm7.fiq_masked,
        g.cpu.mem.aica_regs.raw32(crate::dc::aica::SCIEB),
        g.cpu.mem.aica_regs.raw32(crate::dc::aica::SCIPD),
        g.cpu.mem.aica_regs.mcieb(),
        g.cpu.mem.aica_regs.mcipd(),
        g.cpu.mem.aica_regs.arm_interrupt
    );
    print!("ARM7 registri:");
    for i in 0..16 {
        print!(" r{i}=0x{:08x}", g.arm7.r[i]);
    }
    println!();
    print!("ARM7 ultimi PC:");
    for addr in g.arm7.pc_ring.iter() {
        print!(" 0x{addr:08x}");
    }
    println!();
    let mut pc_hist: Vec<(u32, u64)> = g.arm7.pc_hist.iter().map(|(a, c)| (*a, *c)).collect();
    pc_hist.sort_by(|a, b| b.1.cmp(&a.1));
    println!("ARM7 PC piu' eseguiti:");
    for (addr, count) in pc_hist.iter().take(10) {
        println!("  0x{addr:08x}  {count}");
    }
    println!(
        "ARM7 avvii: ripartenze={} (ARMRST={}) armrst=0x{:x}",
        g.cpu.mem.aica_regs.arm_resets,
        g.cpu.mem.aica_regs.arm_resets,
        g.cpu.mem.aica_regs.raw32(crate::dc::aica::ARMRST)
    );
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
    // L'interfaccia G2: i registri dei canali DMA e le scritture del guest.
    println!("G2 (registri dei canali DMA):");
    for (index, c) in g.cpu.mem.g2.channels.iter().enumerate() {
        println!(
            "  canale {index}: stag=0x{:08x} star=0x{:08x} len=0x{:08x} dir={} en={} st=0x{:08x} susp=0x{:08x}",
            c.stag, c.star, c.len, c.dir, c.en, c.st, c.susp
        );
    }
    for (addr, value) in g.cpu.mem.g2.writes.iter().take(40) {
        println!("  scrittura 0x{addr:08x} = 0x{value:08x}");
    }
    println!(
        "  scritture di sospensione con zero: {}",
        g.cpu.mem.g2.susp_writes
    );
    // Cosa aspetta il programma del suono: gli indirizzi dati piu' letti e
    // scritti (il codice del programma sta sotto 0x2000).
    let mut reads: Vec<(u32, u64)> = g
        .cpu
        .mem
        .arm7_reads
        .iter()
        .filter(|(a, _)| **a >= 0x0000_2000)
        .map(|(a, c)| (*a, *c))
        .collect();
    reads.sort_by(|a, b| b.1.cmp(&a.1));
    println!("indirizzi dati letti dall'ARM7:");
    for (addr, count) in reads.iter().take(15) {
        println!("  0x{addr:08x}  {count}");
    }
    let mut writes: Vec<(u32, u64)> = g
        .cpu
        .mem
        .arm7_writes
        .iter()
        .filter(|(a, _)| **a >= 0x0000_2000)
        .map(|(a, c)| (*a, *c))
        .collect();
    writes.sort_by(|a, b| b.1.cmp(&a.1));
    println!("indirizzi dati scritti dall'ARM7:");
    for (addr, count) in writes.iter().take(15) {
        println!("  0x{addr:08x}  {count}");
    }
    // La parola di handshake: il guest la scrive e aspetta la risposta.
    let mailbox = 0x0081_2418u32;
    println!(
        "parola di handshake 0x{mailbox:08x}: 0x{:08x}",
        g.cpu.mem.read32(mailbox)
    );
    if !g.bios.log.is_empty() {
        println!("registro del BIOS ({} voci):", g.bios.log.len());
        for line in g.bios.log.iter().take(100) {
            println!("  {line}");
        }
    }
    if !g.cpu.mem.maple_log.is_empty() {
        println!("Maple ({} DMA, {} comandi):", g.cpu.mem.maple_dma_count, g.cpu.mem.maple_log.len());
        for line in g.cpu.mem.maple_log.iter().take(20) {
            println!("  {line}");
        }
    }
    if !g.cpu.mem.ata.log.is_empty() {
        println!("GD-ROM ATA ({} voci):", g.cpu.mem.ata.log.len());
        for line in g.cpu.mem.ata.log.iter().take(20) {
            println!("  {line}");
        }
    }
    if !g.cpu.mem.ata.access_log.is_empty() {
        println!("accessi ai registri del drive ({}):", g.cpu.mem.ata.access_log.len());
        for line in g.cpu.mem.ata.access_log.iter().take(40) {
            println!("  {line}");
        }
    }
    if g.cpu.mem.irq_count > 0 || !g.cpu.mem.irq_log.is_empty() {
        println!("interrupt consegnati: {}", g.cpu.mem.irq_count);
        for line in g.cpu.mem.irq_log.iter().take(40) {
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
    if !g.cpu.mem.hw_stats.is_empty() {
        println!("traccia hardware (indirizzo, accessi, ultimo valore, ultimo PC):");
        for ((addr, write), (count, value, pc)) in &g.cpu.mem.hw_stats {
            println!(
                "  0x{addr:08x}  {}  {count:>8}  ultimo 0x{value:08x}  da 0x{pc:08x}",
                if *write { "W" } else { "R" }
            );
        }
    }
    if !g.hotspots.is_empty() {
        let mut v: Vec<(u32, u32)> = g.hotspots.iter().map(|(a, c)| (*a, *c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        println!("PC piu' eseguiti (campioni ogni 64 istruzioni):");
        for (addr, count) in v.iter().take(30) {
            println!("  0x{addr:08x}  {count}");
        }
    }
}


#[cfg(test)]
mod tests {
    use super::video_evidence;

    #[test]
    fn boot_video_keeps_render_requests_separate_from_presentation() {
        assert_eq!(
            video_evidence(6, 32, true, None),
            "boot video: ta_dma=6 ta_packets=32 start_render_written=true original_frame=not_presented"
        );
        assert!(video_evidence(0, 0, false, None).contains("start_render_written=false"));
    }
}
