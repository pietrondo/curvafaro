//! Avvio ed esecuzione del gioco ricompilato.

use crate::dc;
use crate::disc::Disc;

pub struct Game {
    pub cpu: dc::Cpu,
    pub bios: dc::bios::Bios,
    pub disc: Disc,
    pub entry: u32,
    /// Motivo per cui l'esecuzione si è fermata, se si è fermata.
    pub stopped: Option<String>,
    /// Indirizzo da sorvegliare: chi lo scrive e con che valore.
    pub watch: Option<u32>,
    /// (istruzione che ha scritto, valore scritto).
    pub watch_hits: Vec<(u32, u32)>,
    /// Blocchi di codice tradotto eseguiti in nativo.
    pub native_blocks: u64,
}

impl Game {
    /// Carica il programma del gioco dal disco e lo prepara come farebbe la console.
    pub fn boot(disc_path: &str) -> Result<Game, String> {
        let mut disc = Disc::open(disc_path).map_err(|e| format!("disco non aperto: {e}"))?;
        let entries = disc.list().map_err(|e| format!("filesystem non letto: {e}"))?;
        let main = disc
            .find(&entries, "1ST_READ.BIN")
            .ok_or_else(|| "1ST_READ.BIN non trovato sul disco".to_string())?;
        let data = disc
            .read_at(main.lba, main.size as usize)
            .map_err(|e| format!("estrazione fallita: {e}"))?;

        let mut cpu = dc::Cpu::new();
        // il Dreamcast carica il binario a 0x8C010000
        let base = 0x0001_0000usize;
        cpu.mem.ram[base..base + data.len()].copy_from_slice(&data);
        cpu.pc = 0x8C01_0000;
        cpu.r[15] = 0x8C00_F400; // puntatore di pila iniziale del BIOS
        cpu.sr = 0xF0;

        let mut bios = dc::bios::Bios::new();
        bios.install(&mut cpu);

        Ok(Game { cpu, bios, disc, entry: 0x8C01_0000, stopped: None, watch: None, watch_hits: Vec::new(), native_blocks: 0 })
    }

    /// Esegue fino a `max_steps` istruzioni; si ferma se il programma esce
    /// dalla RAM o se resta bloccato in un ciclo stretto.
    pub fn run(&mut self, max_steps: u64) {
        self.run_mode(max_steps, false)
    }

    /// Esecuzione nativa: dove esiste il codice tradotto lo chiama, altrimenti
    /// usa l'interprete per le istruzioni non ancora tradotte.
    pub fn run_native(&mut self, max_steps: u64) {
        self.run_mode(max_steps, true)
    }

    fn run_mode(&mut self, max_steps: u64, native: bool) {
        let mut last_pc = 0u32;
        let mut stuck = 0u64;
        for _ in 0..max_steps {
            if self.bios.dispatch(&mut self.cpu, &mut self.disc) {
                continue;
            }
            let pc = self.cpu.pc;
            if !matches!(
                pc,
                0x0C00_0000..=0x0CFF_FFFF | 0x8C00_0000..=0x8CFF_FFFF | 0xAC00_0000..=0xACFF_FFFF
            ) {
                self.stopped = Some(format!("PC fuori dalla RAM: 0x{pc:08x}"));
                return;
            }
            let before = self.watch.map(|a| self.cpu.mem.read32(a));
            match if native { crate::gen::lookup(pc) } else { None } {
                Some(f) => {
                    f(&mut self.cpu);
                    self.cpu.mem.video.tick(1);
                    self.native_blocks += 1;
                }
                None => {
                    self.cpu.step();
                    self.cpu.mem.video.tick(1);
                }
            }
            if let (Some(a), Some(before)) = (self.watch, before) {
                let now = self.cpu.mem.read32(a);
                if now != before && self.watch_hits.len() < 20 {
                    self.watch_hits.push((pc, now));
                }
            }
            if self.cpu.pc == last_pc {
                stuck += 1;
                if stuck > 5_000_000 {
                    self.stopped = Some(format!("ciclo stretto a 0x{:08x}", self.cpu.pc));
                    return;
                }
            } else {
                stuck = 0;
                last_pc = self.cpu.pc;
            }
        }
    }

    /// Un riassunto dello stato, per lo schermo e per il self-test.
    pub fn status_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        lines.push(format!("Istruzioni eseguite: {}", self.cpu.steps));
        lines.push(format!("Program counter: 0x{:08x}", self.cpu.pc));
        lines.push(format!("Frame video: {}", self.cpu.mem.video.frame));
        lines.push(format!("Chiamate al BIOS registrate: {}", self.bios.log.len()));
        lines.push(format!("Accessi hardware non emulati: {}", self.cpu.mem.unmapped_total));
        if self.native_blocks > 0 {
            lines.push(format!("Blocchi di codice tradotto eseguiti: {}", self.native_blocks));
        }
        if let Some(why) = &self.stopped {
            lines.push(format!("Fermato: {why}"));
        } else {
            lines.push("In esecuzione".to_string());
        }
        lines
    }
}
