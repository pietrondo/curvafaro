// SPDX-License-Identifier: GPL-2.0-or-later
// Derivato da: flyinghead/flycast (https://github.com/flyinghead/flycast) - GPL-2.0 -
// payload del comando GD-ROM 0x28 (GDCC_GET_VERSION) in core/reios/gdrom_hle.cpp;
// bwalsh321/dc-recomp (src/machine/bios.cpp) - GPL-2.0 - conteggio byte trasferiti in status[2].
//! Chiamate di sistema del BIOS Dreamcast.
//!
//! Il BIOS vero riempie quattro vettori all'inizio della RAM con i puntatori ai
//! propri gestori; il gioco carica il puntatore e salta. Qui i vettori
//! puntano a un'area trappola: quando il programma ci arriva, l'esecuzione
//! passa a queste funzioni e ritorna all'indirizzo in PR.
//!
//! Riferimento: https://mc.pp.se/dc/syscalls.html

use super::cpu::Cpu;
use crate::disc::Disc;

pub const VEC_SYSINFO: u32 = 0x8C00_00B0;
pub const VEC_ROMFONT: u32 = 0x8C00_00B4;
pub const VEC_FLASH: u32 = 0x8C00_00B8;
pub const VEC_MISC: u32 = 0x8C00_00BC;
/// Vettore di sistema: riavvio al menu del BIOS.
pub const VEC_SYSTEM: u32 = 0x8C00_00E0;

/// Area in cui mettiamo i nostri gestori finti.
pub const TRAP_BASE: u32 = 0x8C00_0800;

pub struct GdromRequest {
    pub id: u32,
    pub code: u32,
    pub params: u32,
    pub parameter_words: [u32; 6],
    pub done: bool,
    pub status: [u32; 4],
}

pub struct Bios {
    pub flash: Vec<u8>,
    pub requests: Vec<GdromRequest>,
    pub next_id: u32,
    /// Gestori installati dal gioco per le superfunzioni del vettore MISC.
    pub handlers: [u32; 8],
    pub sector_mode: [u32; 4],
    pub log: Vec<String>,
    pub gdrom_inited: bool,
    /// Il gioco ha chiesto il riavvio al menu del BIOS (vettore 0x8C0000E0).
    pub system_reset: bool,
    /// Uncapped GD-ROM telemetry (never drowned out by bios.log's 200-entry cap).
    pub gdrom_cmd_counts: std::collections::BTreeMap<u32, u64>,
    pub gdrom_r7_counts: std::collections::BTreeMap<u32, u64>,
    pub gdrom_reads: u64,
    pub gdrom_sectors: u64,
    pub recent_gdrom: std::collections::VecDeque<String>,
}

const FLASH_PARTS: [(u32, u32); 5] = [
    (0x1A000, 0x2000),
    (0x18000, 0x2000),
    (0x1C000, 0x4000),
    (0x10000, 0x8000),
    (0x00000, 0x10000),
];
const MAX_READ_SECTORS: u32 = 8192;

impl Bios {
    pub fn new() -> Bios {
        let mut flash = vec![0xFF; 128 * 1024];
        // EU PAL factory record (matching bwalsh321/dc-recomp src/machine/bios.cpp:128-132).
        flash[0x1A000..0x1A010].copy_from_slice(b"00211Dreamcast  ");
        flash[0x1A056..0x1A05E].copy_from_slice(&[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0]);
        Bios {
            flash,
            requests: Vec::new(),
            next_id: 1,
            handlers: [0; 8],
            sector_mode: [0, 8192, 2048, 2048],
            log: Vec::new(),
            gdrom_inited: false,
            system_reset: false,
            gdrom_cmd_counts: std::collections::BTreeMap::new(),
            gdrom_r7_counts: std::collections::BTreeMap::new(),
            gdrom_reads: 0,
            gdrom_sectors: 0,
            recent_gdrom: std::collections::VecDeque::with_capacity(24),
        }
    }

    pub fn note(&mut self, what: String) {
        if self.log.len() < 200 {
            self.log.push(what);
        }
    }

    fn note_gdrom_event(&mut self, what: String) {
        if self.recent_gdrom.len() >= 24 {
            self.recent_gdrom.pop_front();
        }
        self.recent_gdrom.push_back(what);
    }

    /// Scrive i vettori: il gioco li legge e salta ai nostri gestori.
    pub fn install(&self, cpu: &mut Cpu) {
        let traps = [
            (VEC_SYSINFO, TRAP_BASE),
            (VEC_ROMFONT, TRAP_BASE + 4),
            (VEC_FLASH, TRAP_BASE + 8),
            (VEC_MISC, TRAP_BASE + 12),
            (VEC_SYSTEM, TRAP_BASE + 16),
        ];
        for (slot, handler) in traps {
            cpu.mem.write32(slot, handler);
        }
    }

    /// Se il programma è entrato in un gestore, esegue la chiamata di sistema.
    pub fn dispatch(&mut self, cpu: &mut Cpu, disc: &mut Disc) -> bool {
        let pc = cpu.pc;
        if pc < TRAP_BASE || pc >= TRAP_BASE + 20 {
            return false;
        }
        let vector = (pc - TRAP_BASE) / 4;
        let ret = cpu.pr;
        // Una riga per chiamata: vettore, chiamante e registri, per confrontarla
        // con la stessa copia PAL in Flycast.
        self.note(format!(
            "BIOS vettore {vector} da 0x{ret:08x} r4=0x{:08x} r5=0x{:08x} r6=0x{:08x} r7=0x{:08x}",
            cpu.r[4], cpu.r[5], cpu.r[6], cpu.r[7]
        ));
        match vector {
            0 => self.sysinfo(cpu),
            1 => self.romfont(cpu),
            2 => self.flashrom(cpu),
            3 => self.misc(cpu, disc),
            _ => {
                // Vettore di sistema: il gioco chiede il riavvio al menu del
                // BIOS (tipicamente dopo un errore del GD-ROM).
                self.note(format!(
                    "SYSTEM vettore: riavvio al menu da 0x{ret:08x} (r4=0x{:08x} r5=0x{:08x})",
                    cpu.r[4], cpu.r[5]
                ));
                self.system_reset = true;
                cpu.r[0] = 0;
            }
        }
        cpu.pc = ret;
        true
    }

    fn sysinfo(&mut self, cpu: &mut Cpu) {
        let r7 = cpu.r[7];
        match r7 {
            0 => {
                // SYSINFO_INIT: prepara i dati di sistema in 8C000068-8C00007F
                // copiando l'ID di 8 byte dalla FlashROM (offset 0x1A056).
                for i in 0..8usize {
                    cpu.mem.write8(0x8C00_0068 + i as u32, self.flash[0x1A056 + i]);
                }
                for i in 2..6u32 {
                    cpu.mem.write32(0x8C00_0068 + i * 4, 0);
                }
                cpu.r[0] = 0;
            }
            2 => {
                // SYSINFO_ICON: r4 = icona, r5 = destinazione (704 byte)
                cpu.r[0] = 0xFFFF_FFFF; // -1: lettura fallita
            }
            3 => {
                // SYSINFO_ID: puntatore all'identificativo di 8 byte
                cpu.r[0] = 0x8C00_0068;
            }
            _ => {
                self.note(format!("SYSINFO non implementata: r7={r7}"));
                cpu.r[0] = 0;
            }
        }
    }

    fn romfont(&mut self, cpu: &mut Cpu) {
        let r1 = cpu.r[1];
        self.note(format!("ROMFONT richiesta: r1={r1}"));
        cpu.r[0] = 0;
    }

    fn flashrom(&mut self, cpu: &mut Cpu) {
        let r7 = cpu.r[7];
        match r7 {
            0 => {
                // FLASHROM_INFO: r4 = partizione, r5 = due interi (offset, dimensione)
                let part = cpu.r[4] as usize;
                let out = cpu.r[5];
                if let Some(&(off, size)) = FLASH_PARTS.get(part) {
                    cpu.mem.write32(out, off);
                    cpu.mem.write32(out + 4, size);
                    cpu.r[0] = 0;
                } else {
                    cpu.r[0] = 0xFFFF_FFFF;
                }
            }
            1 => {
                // FLASHROM_READ: r4 = posizione, r5 = destinazione, r6 = byte.
                // 0 = successo (bwalsh321/dc-recomp src/machine/bios.cpp:213-215):
                // qualsiasi altro valore induce il gioco a cancellare e riscrivere la partizione.
                let start = cpu.r[4] as usize;
                let dst = cpu.r[5];
                let len = cpu.r[6] as usize;
                if start.saturating_add(len) <= self.flash.len() {
                    for i in 0..len {
                        cpu.mem.write8(dst.wrapping_add(i as u32), self.flash[start + i]);
                    }
                    cpu.r[0] = 0;
                } else {
                    cpu.r[0] = 0xFFFF_FFFF;
                }
            }
            2 => {
                // FLASHROM_WRITE: r4 = posizione, r5 = origine, r6 = byte
                let start = cpu.r[4] as usize;
                let src = cpu.r[5];
                let len = cpu.r[6] as usize;
                let mut done = 0usize;
                while done < len && start + done < self.flash.len() {
                    let v = cpu.mem.read8(src + done as u32);
                    // si possono solo scrivere 0 dove c'è 1
                    self.flash[start + done] &= v;
                    done += 1;
                }
                cpu.r[0] = done as u32;
            }
            3 => {
                // FLASHROM_DELETE: r4 = inizio partizione
                let start = cpu.r[4];
                if let Some(&(off, size)) = FLASH_PARTS.iter().find(|&&(o, _)| o == start) {
                    self.flash[off as usize..(off + size) as usize].fill(0xFF);
                    cpu.r[0] = 0;
                } else {
                    cpu.r[0] = 0xFFFF_FFFF;
                }
            }
            _ => {
                self.note(format!("FLASHROM non implementata: r7={r7}"));
                cpu.r[0] = 0xFFFF_FFFF;
            }
        }
    }

    fn misc(&mut self, cpu: &mut Cpu, disc: &mut Disc) {
        let r6 = cpu.r[6] as i32;
        let r7 = cpu.r[7];
        if r6 == -1 {
            match r7 {
                0 => {
                    self.install(cpu);
                    cpu.r[0] = 0;
                }
                1 => {
                    // MISC_SETVECTOR: r4 = superfunzione, r5 = gestore o 0
                    let sup = (cpu.r[4] & 7) as usize;
                    self.handlers[sup] = cpu.r[5];
                    self.note(format!("MISC_SETVECTOR: superfunzione {sup} -> 0x{:08x}", cpu.r[5]));
                    cpu.r[0] = 0;
                }
                _ => {
                    self.note(format!("MISC non implementata: r7={r7}"));
                    cpu.r[0] = 0;
                }
            }
            return;
        }
        if r6 >= 1 && r6 <= 7 {
            let handler = self.handlers[r6 as usize];
            if handler != 0 {
                // il gioco ha installato un gestore proprio: lo eseguiamo
                cpu.pc = handler;
                return;
            }
            self.note(format!("superfunzione {r6} senza gestore"));
            cpu.r[0] = 0xFFFF_FFFF;
            return;
        }
        // r6 == 0: GDROM
        self.gdrom(cpu, disc, r7);
    }

    fn gdrom(&mut self, cpu: &mut Cpu, disc: &mut Disc, r7: u32) {
        *self.gdrom_r7_counts.entry(r7).or_insert(0) += 1;
        match r7 {
            3 => {
                self.gdrom_inited = true;
                self.note("GDROM_INIT".into());
            }
            4 => {
                // GDROM_CHECK_DRIVE: r4 = due interi (stato, tipo disco)
                let out = cpu.r[4];
                cpu.mem.write32(out, 2); // in standby
                cpu.mem.write32(out + 4, 0x80); // GDROM
                cpu.r[0] = 0;
            }
            10 => {
                // GDROM_SECTOR_MODE: r4 = 4 interi (0 = imposta, 1 = interroga)
                let p = cpu.r[4];
                let get = cpu.mem.read32(p);
                if get == 0 {
                    for i in 0..4usize {
                        self.sector_mode[i] = cpu.mem.read32(p + (i as u32) * 4);
                    }
                    cpu.r[0] = 0;
                } else {
                    for i in 0..4usize {
                        cpu.mem.write32(p + (i as u32) * 4, self.sector_mode[i]);
                    }
                    cpu.r[0] = 0;
                }
            }
            0 => {
                // GDROM_SEND_COMMAND: r4 = codice, r5 = blocco parametri
                let code = cpu.r[4];
                let params = cpu.r[5];
                let id = self.next_id;
                self.next_id += 1;
                let mut words = [0u32; 8];
                for (i, w) in words.iter_mut().enumerate() {
                    *w = cpu.mem.read32(params + (i as u32) * 4);
                }
                let msg = format!(
                    "GDROM_SEND_COMMAND id={id} codice=0x{code:02x} parametri=0x{params:08x} [{:08x} {:08x} {:08x} {:08x} {:08x} {:08x}]",
                    words[0], words[1], words[2], words[3], words[4], words[5]
                );
                *self.gdrom_cmd_counts.entry(code).or_insert(0) += 1;
                self.note_gdrom_event(msg.clone());
                self.note(msg);
                self.requests.push(GdromRequest {
                    id,
                    code,
                    params,
                    parameter_words: words[..6].try_into().expect("six GD-ROM words"),
                    done: false,
                    status: [0; 4],
                });
                cpu.r[0] = id;
            }
            1 => {
                // GDROM_CHECK_COMMAND: r4 = id, r5 = 4 interi di stato
                let id = cpu.r[4];
                let out = cpu.r[5];
                let mut result = 0u32;
                if let Some(pos) = self.requests.iter().position(|r| r.id == id) {
                    let done = self.requests[pos].done;
                    result = if done { 2 } else { 1 };
                    for i in 0..4usize {
                        cpu.mem.write32(out + (i as u32) * 4, self.requests[pos].status[i]);
                    }
                    if done {
                        // come il BIOS vero: la prima interrogazione dice
                        // "completato", la successiva "nessuna richiesta".
                        self.requests.remove(pos);
                    }
                }
                self.note(format!("GDROM_CHECK id={id} -> {result}"));
                cpu.r[0] = result;
            }
            2 => {
                // GDROM_MAINLOOP: esegue le richieste in coda
                let pending: Vec<usize> = self
                    .requests
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| !r.done)
                    .map(|(i, _)| i)
                    .collect();
                for i in pending {
                    let code = self.requests[i].code;
                    let words = self.requests[i].parameter_words;
                    let transferred = self.run_gdrom_command(cpu, disc, code, words);
                    self.requests[i].status[2] = transferred;
                    self.requests[i].done = true;
                }
            }
            8 => {
                // GDROM_ABORT_COMMAND
                let id = cpu.r[4];
                self.requests.retain(|r| r.id != id);
                cpu.r[0] = 0;
            }
            9 => { /* GDROM_RESET */ }
            _ => {
                let msg = format!("GDROM non implementata: r7={r7}");
                self.note_gdrom_event(msg.clone());
                self.note(msg);
                cpu.r[0] = 0xFFFF_FFFF;
            }
        }
    }

    /// Esegue un comando del GD-ROM e restituisce il numero di byte trasferiti.
    fn run_gdrom_command(
        &mut self,
        cpu: &mut Cpu,
        disc: &mut Disc,
        code: u32,
        words: [u32; 6],
    ) -> u32 {
        self.note(format!(
            "esecuzione comando GDROM 0x{code:02x}: [{:08x} {:08x} {:08x} {:08x} {:08x} {:08x}]",
            words[0], words[1], words[2], words[3], words[4], words[5]
        ));
        match code {
            // Lettura di settori PIO (0x10) e DMA (0x11): FAD, quanti, destinazione.
            0x10 | 0x11 => {
                let fad = words[0];
                let count = words[1].min(MAX_READ_SECTORS);
                let dest = words[2];
                if fad < 150 {
                    self.note(format!("GDROM READ: FAD non valido 0x{fad:08x}"));
                    return 0;
                }
                let lba = fad - 150;
                let total = count as usize * 2048;
                let mut read_sectors = 0u32;
                match disc.read_at(lba, total) {
                    Ok(data) => {
                        read_sectors = ((data.len() + 2047) / 2048) as u32;
                        cpu.mem.write_ram_block(dest, &data);
                    }
                    Err(e) => {
                        for i in 0..count {
                            match disc.read_sector(lba + i) {
                                Ok(sector) => {
                                    cpu.mem.write_ram_block(dest.wrapping_add(i * 2048), &sector);
                                    read_sectors += 1;
                                }
                                Err(_) => {
                                    self.note(format!("GDROM READ fallita a LBA {lba}: {e}"));
                                    return read_sectors * 2048;
                                }
                            }
                        }
                    }
                }
                let msg = format!(
                    "GDROM READ ok: FAD 0x{fad:08x} ({read_sectors} settori) -> 0x{dest:08x}"
                );
                self.gdrom_reads += 1;
                self.gdrom_sectors += read_sectors as u64;
                self.note_gdrom_event(msg.clone());
                self.note(msg);
                read_sectors * 2048
            }
            // GDCC_GETTOC2 (0x13): writes 102 native LE 32-bit TOC entries
            // (99 tracks + first + last + leadout), matching Flycast
            // core/reios/gdrom_hle.cpp:GDROM_HLE_ReadTOC (GPL-2.0).
            0x13 => {
                let dest = words[1];
                let disc_toc = disc.toc();
                let mut toc = [0xFFFF_FFFFu32; 102];
                for track in &disc_toc.tracks {
                    if (1..=99).contains(&track.number) {
                        let attr = ((track.ctrl as u32) << 4) | 1;
                        toc[(track.number - 1) as usize] =
                            (attr << 24) | (track.start_fad & 0x00FF_FFFF);
                    }
                }
                if let (Some(first), Some(last)) = (disc_toc.tracks.first(), disc_toc.tracks.last()) {
                    let first_attr = ((first.ctrl as u32) << 4) | 1;
                    let last_attr = ((last.ctrl as u32) << 4) | 1;
                    toc[99] = (first_attr << 24) | ((first.number as u32) << 16);
                    toc[100] = (last_attr << 24) | ((last.number as u32) << 16);
                    toc[101] = (last_attr << 24) | (disc_toc.leadout_fad & 0x00FF_FFFF);
                }
                for (i, &word) in toc.iter().enumerate() {
                    cpu.mem.write32(dest.wrapping_add((i as u32) * 4), word);
                }
                self.note(format!(
                    "GDROM GETTOC2 (0x13) area={} tracks={} -> 0x{dest:08x}",
                    words[0],
                    disc_toc.tracks.len()
                ));
                (toc.len() * 4) as u32
            }
            // TOC and session information: this copy's geometry is known.
            0x18 => {
                self.note(format!("GDROM comando 0x{code:02x} accettato"));
                0
            }
            // GDCC_GET_VERSION (0x28): copia la stringa di versione da 28 byte
            // come Flycast (core/reios/gdrom_hle.cpp, GPL-2.0).
            0x28 => {
                let dest = words[0];
                let version = b"GDC Version 1.10 1999-03-31\x02";
                for (i, b) in version.iter().enumerate() {
                    cpu.mem.write8(dest.wrapping_add(i as u32), *b);
                }
                self.note(format!(
                    "GDROM GET_VERSION (0x28) -> 0x{dest:08x} ({} byte)",
                    version.len()
                ));
                version.len() as u32
            }
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gdrom_get_version_writes_flycast_version_string_using_captured_params() {
        let disc_path = std::env::temp_dir().join(format!("segagt-empty-{}.nrg", std::process::id()));
        std::fs::write(&disc_path, []).unwrap();
        let mut disc = Disc::open(disc_path.to_str().unwrap()).unwrap();
        let mut cpu = Cpu::new();
        let mut bios = Bios::new();
        let params = 0x8C00_F000;
        let destination = 0x8C00_F100;
        let status_out = 0x8C00_F200;
        cpu.mem.write32(params, destination);
        cpu.mem.write32(params + 4, 0x1122_3344);
        cpu.mem.write32(params + 8, 0x5566_7788);
        cpu.mem.write32(destination, 0xA5A5_5A5A);

        cpu.r[4] = 0x28;
        cpu.r[5] = params;
        bios.gdrom(&mut cpu, &mut disc, 0);
        let req_id = cpu.r[0];
        for offset in (0..24).step_by(4) {
            cpu.mem.write32(params + offset, 0xDEAD_BEEF);
        }
        bios.gdrom(&mut cpu, &mut disc, 2);

        let expected = b"GDC Version 1.10 1999-03-31\x02";
        let actual: Vec<u8> = (0..expected.len())
            .map(|i| cpu.mem.read8(destination + i as u32))
            .collect();
        assert_eq!(actual.as_slice(), expected);
        assert_eq!(cpu.mem.read32(params), 0xDEAD_BEEF);
        assert!(bios.log.iter().any(|entry| entry.contains("GDROM GET_VERSION (0x28)")));

        cpu.r[4] = req_id;
        cpu.r[5] = status_out;
        bios.gdrom(&mut cpu, &mut disc, 1);
        assert_eq!(cpu.r[0], 2);
        assert_eq!(cpu.mem.read32(status_out + 8), 28);
    }

    #[test]
    fn flashrom_info_and_read_return_zero_on_success_and_real_partitions() {
        let mut cpu = Cpu::new();
        let mut bios = Bios::new();
        let out = 0x8C00_F000;
        let expected_parts = [
            (0x1A000u32, 0x2000u32),
            (0x18000u32, 0x2000u32),
            (0x1C000u32, 0x4000u32),
            (0x10000u32, 0x8000u32),
            (0x00000u32, 0x10000u32),
        ];
        for (part, &(off, size)) in expected_parts.iter().enumerate() {
            cpu.r[4] = part as u32;
            cpu.r[5] = out;
            cpu.r[7] = 0; // FLASHROM_INFO
            bios.flashrom(&mut cpu);
            assert_eq!(cpu.r[0], 0);
            assert_eq!(cpu.mem.read32(out), off);
            assert_eq!(cpu.mem.read32(out + 4), size);
        }
        cpu.r[4] = 5;
        cpu.r[7] = 0;
        bios.flashrom(&mut cpu);
        assert_eq!(cpu.r[0], 0xFFFF_FFFF);

        // FLASHROM_READ factory record at 0x1A000 returns 0 on success.
        let dst = 0x8C00_F100;
        cpu.r[4] = 0x1A000;
        cpu.r[5] = dst;
        cpu.r[6] = 16;
        cpu.r[7] = 1;
        bios.flashrom(&mut cpu);
        assert_eq!(cpu.r[0], 0);
        let read_back: Vec<u8> = (0..16).map(|i| cpu.mem.read8(dst + i)).collect();
        assert_eq!(&read_back, b"00211Dreamcast  ");

        // Out-of-bounds read returns -1.
        cpu.r[4] = 0x1FFF0;
        cpu.r[5] = dst;
        cpu.r[6] = 64;
        cpu.r[7] = 1;
        bios.flashrom(&mut cpu);
        assert_eq!(cpu.r[0], 0xFFFF_FFFF);

        // FLASHROM_DELETE only accepts real partition bases.
        cpu.r[4] = 0x12345;
        cpu.r[7] = 3;
        bios.flashrom(&mut cpu);
        assert_eq!(cpu.r[0], 0xFFFF_FFFF);

        cpu.r[4] = 0x1A000;
        cpu.r[7] = 3;
        bios.flashrom(&mut cpu);
        assert_eq!(cpu.r[0], 0);
        assert_eq!(bios.flash[0x1A000], 0xFF);
    }

    #[test]
    fn gdrom_gettoc2_populates_102_word_toc_and_reports_408_bytes() {
        let disc_path = std::env::temp_dir().join(format!("segagt-gettoc2-{}.nrg", std::process::id()));
        std::fs::write(&disc_path, []).unwrap();
        let mut disc = Disc::open(disc_path.to_str().unwrap()).unwrap();
        let mut cpu = Cpu::new();
        let mut bios = Bios::new();
        let params = 0x8C00_F000;
        let dest = 0x8C00_F100;
        let status_out = 0x8C00_F300;
        cpu.mem.write32(params, 0); // area 0
        cpu.mem.write32(params + 4, dest);

        cpu.r[4] = 0x13; // GDCC_GETTOC2
        cpu.r[5] = params;
        bios.gdrom(&mut cpu, &mut disc, 0);
        let req_id = cpu.r[0];
        bios.gdrom(&mut cpu, &mut disc, 2);

        let _ = std::fs::remove_file(&disc_path);

        // First track entry must have valid FAD >= 150 and ADR=1.
        let track1 = cpu.mem.read32(dest);
        assert_eq!((track1 >> 24) & 0xF, 1);
        assert!(track1 & 0x00FF_FFFF >= 150);
        // Unused track slot must be 0xFFFF_FFFF.
        assert_eq!(cpu.mem.read32(dest + 50 * 4), 0xFFFF_FFFF);
        // First/last track entries (99, 100) and leadout (101) must be populated.
        let first_info = cpu.mem.read32(dest + 99 * 4);
        let last_info = cpu.mem.read32(dest + 100 * 4);
        let leadout = cpu.mem.read32(dest + 101 * 4);
        assert_eq!((first_info >> 16) & 0xFF, 1);
        assert!(((last_info >> 16) & 0xFF) >= 1);
        assert!(leadout & 0x00FF_FFFF > (track1 & 0x00FF_FFFF));

        cpu.r[4] = req_id;
        cpu.r[5] = status_out;
        bios.gdrom(&mut cpu, &mut disc, 1);
        assert_eq!(cpu.r[0], 2);
        assert_eq!(cpu.mem.read32(status_out + 8), 408);
    }

    #[test]
    fn gdrom_read_cap_covers_large_sega_gt_reads() {
        assert_eq!(MAX_READ_SECTORS, 8192);
        assert!(MAX_READ_SECTORS > 0x2a6);
    }
}
