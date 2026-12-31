//! Avvio ed esecuzione del gioco ricompilato.

use crate::dc;
use crate::disc::Disc;

/// Watchdog sample: LAST_PC/LAST_STAGE track coarse execution progress; the
/// interpreter updates them every 4096 instructions, without per-instruction
/// stage transitions for performance.
pub static LAST_PC: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static LAST_STAGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[derive(Clone, Debug)]
pub struct BootEvent {
    pub instruction: u64,
    pub kind: &'static str,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct MissingAotEntry {
    pub pc: u32,
    pub caller_pc: u32,
    pub caller_op: crate::sh4::Op,
    pub first_step: u64,
    pub hits: u64,
    pub in_image: bool,
}

#[derive(Clone, Debug)]
pub struct UnemittedOpHit {
    pub op: crate::sh4::Op,
    pub first_pc: u32,
    pub first_raw: u16,
    pub first_step: u64,
    pub hits: u64,
}

pub struct AotAudit {
    pub image: Vec<u8>,
    pub known_blocks: std::collections::HashSet<u32>,
    pub context_pcs: std::collections::HashSet<u32>,
    pub missing_entries: std::collections::BTreeMap<u32, MissingAotEntry>,
    pub unemitted_ops: std::collections::BTreeMap<String, UnemittedOpHit>,
    pub need_block_lookup: bool,
    pub last_ctrl_pc: u32,
    pub last_ctrl_op: crate::sh4::Op,
    op_supported_normal: [u8; 256],
    op_supported_ctx: [u8; 256],
}

impl AotAudit {
    pub fn new(
        image: Vec<u8>,
        known_blocks: std::collections::HashSet<u32>,
        context_pcs: std::collections::HashSet<u32>,
    ) -> Self {
        Self {
            image,
            known_blocks,
            context_pcs,
            missing_entries: std::collections::BTreeMap::new(),
            unemitted_ops: std::collections::BTreeMap::new(),
            need_block_lookup: true,
            last_ctrl_pc: 0,
            last_ctrl_op: crate::sh4::Op::Nop,
            op_supported_normal: [0; 256],
            op_supported_ctx: [0; 256],
        }
    }

    pub fn has_block(&self, pc: u32) -> bool {
        if self.known_blocks.contains(&pc) {
            return true;
        }
        (0xAC00_0000..=0xACFF_FFFF).contains(&pc)
            && self.known_blocks.contains(&pc.wrapping_sub(0x2000_0000))
    }

    fn is_control_op(op: crate::sh4::Op) -> bool {
        matches!(
            op,
            crate::sh4::Op::Bra
                | crate::sh4::Op::Bsr
                | crate::sh4::Op::Bt
                | crate::sh4::Op::Bf
                | crate::sh4::Op::BtS
                | crate::sh4::Op::BfS
                | crate::sh4::Op::Jmp
                | crate::sh4::Op::Jsr
                | crate::sh4::Op::Braf
                | crate::sh4::Op::Bsrf
                | crate::sh4::Op::Rts
                | crate::sh4::Op::Rte
        )
    }

    #[inline]
    fn check_op(&mut self, pc: u32, raw: u16, op: crate::sh4::Op, step: u64) {
        let idx = op as usize;
        let ctx = !self.context_pcs.is_empty() && self.context_pcs.contains(&pc);
        let cache = if ctx {
            &mut self.op_supported_ctx
        } else {
            &mut self.op_supported_normal
        };
        let state = cache[idx];
        let supported = if state != 0 {
            state == 1
        } else {
            let ok = crate::sh4::emit::supports_op(op, ctx);
            cache[idx] = if ok { 1 } else { 2 };
            ok
        };
        if !supported {
            let key = format!("{op:?}");
            let entry = self.unemitted_ops.entry(key).or_insert(UnemittedOpHit {
                op,
                first_pc: pc,
                first_raw: raw,
                first_step: step,
                hits: 0,
            });
            entry.hits += 1;
        }
    }

    fn observe_step(&mut self, pc: u32, step: u64, mem: &mut dc::mem::Memory) {
        if self.need_block_lookup {
            if !self.has_block(pc) {
                let base = if (0xAC00_0000..=0xACFF_FFFF).contains(&pc) {
                    0xAC01_0000u32
                } else {
                    0x8C01_0000u32
                };
                let in_image = pc >= base
                    && (pc.wrapping_sub(base) as usize) + 2 <= self.image.len()
                    && (pc & 1) == 0;
                let entry = self.missing_entries.entry(pc).or_insert(MissingAotEntry {
                    pc,
                    caller_pc: self.last_ctrl_pc,
                    caller_op: self.last_ctrl_op,
                    first_step: step,
                    hits: 0,
                    in_image,
                });
                entry.hits += 1;
                if in_image {
                    let discovered =
                        crate::sh4::discover::discover_from(&self.image, base, &[pc], 64);
                    for func in &discovered {
                        for block in &func.blocks {
                            self.known_blocks.insert(block.addr);
                        }
                    }
                } else {
                    self.known_blocks.insert(pc);
                }
            }
            self.need_block_lookup = false;
        }
        let word = mem.read16(pc);
        let insn = crate::sh4::decode(word, pc);
        self.check_op(pc, word, insn.op, step);
        if insn.op.is_delayed() {
            let dpc = pc.wrapping_add(2);
            let dword = mem.read16(dpc);
            let dinsn = crate::sh4::decode(dword, dpc);
            self.check_op(dpc, dword, dinsn.op, step);
        }
        if Self::is_control_op(insn.op) {
            self.need_block_lookup = true;
            self.last_ctrl_pc = pc;
            self.last_ctrl_op = insn.op;
        }
    }
}

fn untranslated_native_reason(native: bool, pc: u32) -> Option<String> {
    native.then(|| format!("AOT block not compiled for guest PC 0x{pc:08x}"))
}

fn check_guest_image_fits(ram_len: usize, base: usize, data_len: usize) -> Result<(), String> {
    if data_len > ram_len.saturating_sub(base) {
        Err(format!("1ST_READ.BIN too large for guest RAM: {data_len} bytes"))
    } else {
        Ok(())
    }
}

/// Fixed-size 64-entry ring buffer of recent guest PCs (zero heap churn).
#[derive(Clone)]
pub struct PcRing {
    buf: [u32; 64],
    head: usize,
    len: usize,
}

impl Default for PcRing {
    fn default() -> Self {
        Self { buf: [0; 64], head: 0, len: 0 }
    }
}

impl PcRing {
    #[inline(always)]
    pub fn push(&mut self, pc: u32) {
        self.buf[self.head] = pc;
        self.head = (self.head + 1) & 63;
        if self.len < 64 {
            self.len += 1;
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        let start = if self.len < 64 { 0 } else { self.head };
        (0..self.len).map(move |i| self.buf[(start + i) & 63])
    }
}

pub struct Game {
    pub cpu: dc::Cpu,
    /// L'ARM7 dell'AICA: esegue il programma del suono che il gioco copia
    /// nella wave memory.
    pub arm7: dc::arm7::Arm7,
    pub bios: dc::bios::Bios,
    pub disc: Disc,
    pub entry: u32,
    pub program_sha256: String,
    /// Motivo per cui l'esecuzione si è fermata, se si è fermata.
    pub stopped: Option<String>,
    /// Indirizzo da sorvegliare: chi lo scrive e con che valore.
    pub watch: Option<u32>,
    /// (PC osservato, valore osservato, PR osservato). In AOT il PC è quello
    /// d'ingresso al blocco e PR è letto dopo, quindi possono non coincidere
    /// con il singolo store.
    pub watch_hits: Vec<(u32, u32, u32)>,
    /// Blocchi di codice tradotto eseguiti in nativo.
    pub native_blocks: u64,
    /// Ordered host-visible boot events (BIOS calls and delivered IRQs only).
    pub events: Vec<BootEvent>,
    /// Ultimi indirizzi eseguiti, per capire dove si è rotto il flusso.
    pub recent: PcRing,
    /// Prima volta che PR è diventato un indirizzo fuori dalla RAM:
    /// (istruzione che lo ha causato, PR, R15).
    pub bad_pr: Option<(u32, u32, u32)>,
    /// Prima volta che la pila è scesa sotto l'area di guardia: (istruzione, R15).
    pub sp_low: Option<(u32, u32)>,
    /// Frame mostrato dal PVR2, se il guest ha abilitato il display.
    pub frame: Option<dc::pvr2::Frame>,
    /// Campioni di PC per capire dove passa il tempo (diagnostica).
    pub hotspots: std::collections::BTreeMap<u32, u32>,
    pub hotspot: bool,
    /// Punto di rottura per la diagnostica: si ferma lì e stampa lo stato.
    pub break_at: Option<u32>,
    /// Fast-forward the verified side-effect-free SH-4 spin loop scanline-by-scanline.
    pub idle_skip: bool,
    /// Number of SH-4 cycles fast-forwarded in idle wait loops (diagnostic).
    pub idle_skipped_steps: u64,
    /// Optional single-pass AOT coverage & opcode gap audit (interpreter mode only).
    pub aot_audit: Option<AotAudit>,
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
        let program_sha256 = crate::sha256::sha256(&data);
        if crate::verify::known_revision(&program_sha256).is_none() {
            return Err(format!(
                "copia non riconosciuta: 1ST_READ.BIN sha256 {program_sha256}"
            ));
        }

        let mut cpu = dc::Cpu::new();
        // il Dreamcast carica il binario a 0x8C010000
        let base = 0x0001_0000usize;
        check_guest_image_fits(cpu.mem.ram.len(), base, data.len())?;
        cpu.mem.vmu.attach_file(dc::vmu::default_vmu_path());
        cpu.mem.ram[base..base + data.len()].copy_from_slice(&data);
        cpu.pc = 0x8C01_0000;
        cpu.r[15] = 0x8C00_F400; // puntatore di pila iniziale del BIOS
        // Il BIOS lascia la CPU in modalità supervisore (MD=1) con gli
        // interrupt mascherati. Senza MD la prima LDC SR del gioco non può
        // riportare la CPU in supervisore.
        cpu.sr = 0x4000_00F0;
        // La BIOS della console lascia VBR sull'area dei suoi gestori in RAM:
        // i giochi scrivono i propri gestori nella tabella in 0x8C000000.
        cpu.vbr = 0x8C00_0000;

        let bios = dc::bios::Bios::new();
        bios.install(&mut cpu);

        Ok(Game { cpu, arm7: dc::arm7::Arm7::new(), bios, disc, entry: 0x8C01_0000, program_sha256, stopped: None, watch: None, watch_hits: Vec::new(), native_blocks: 0, events: Vec::new(), recent: PcRing::default(), bad_pr: None, sp_low: None, frame: None, hotspots: std::collections::BTreeMap::new(), hotspot: false, break_at: None, idle_skip: true, idle_skipped_steps: 0, aot_audit: None })
    }

    /// Esegue fino a `max_steps` istruzioni; si ferma se il programma esce
    /// dalla RAM o se resta bloccato in un ciclo stretto.
    pub fn run(&mut self, max_steps: u64) {
        self.run_mode(max_steps, false, false);
        self.refresh_display_frame();
    }

    fn refresh_display_frame(&mut self) {
        let gpu_has_scene = self.cpu.mem.gpu_scene_only
            && self
                .cpu
                .mem
                .last_ta_scene
                .as_ref()
                .is_some_and(|s| !s.batches.is_empty());
        if !gpu_has_scene {
            self.frame = dc::pvr2::display_frame(&self.cpu.mem);
        }
    }

    fn validate_native_ready(&mut self) -> bool {
        if !crate::gen::is_compiled() {
            self.stopped = Some("native execution unavailable: generated game module was not compiled".to_string());
            return false;
        }
        match option_env!("SEGAGT_GAME_STAMP") {
            Some(stamp) if stamp == self.program_sha256 => true,
            Some(stamp) => {
                self.stopped = Some(format!(
                    "native execution refused: AOT stamp {} does not match loaded game {}",
                    &stamp[..stamp.len().min(12)],
                    &self.program_sha256[..self.program_sha256.len().min(12)]
                ));
                false
            }
            None => {
                self.stopped = Some("native execution unavailable: AOT module has no game stamp".to_string());
                false
            }
        }
    }

    /// Esecuzione con blocchi tradotti. Refuse to call this native execution
    /// when the generated module is absent from this executable.
    pub fn run_native(&mut self, max_steps: u64) {
        if !self.validate_native_ready() {
            return;
        }
        self.cpu.aot_fault = None;
        self.run_mode(max_steps, true, false);
        self.refresh_display_frame();
    }

    /// Runs native AOT blocks until the next Dreamcast render or VBlank frame
    /// completes, capped at `max_steps` SH-4 instructions for UI responsiveness.
    pub fn run_native_frame(&mut self, max_steps: u64) {
        if !self.validate_native_ready() {
            return;
        }
        self.cpu.aot_fault = None;
        self.run_mode(max_steps, true, true);
        self.refresh_display_frame();
    }

    fn run_mode(&mut self, max_steps: u64, native: bool, stop_on_frame: bool) {
        let start_steps = self.cpu.steps;
        let start_renders = self.cpu.mem.render_count;
        let start_vframe = self.cpu.mem.video.frame;
        // La variabile d'ambiente si legge una volta: chiedere al sistema a
        // ogni blocco eseguito costa piu' del blocco stesso.
        let irq_probe = std::env::var_os("SEGAGT_IRQ_PROBE").is_some();
        // Con SEGAGT_PROGRESS il boot stampa i contatori ogni milione di
        // istruzioni: serve a capire dove va il tempo quando il gioco rallenta.
        let progress = std::env::var_os("SEGAGT_PROGRESS").is_some();
        if native
            && !irq_probe
            && !progress
            && self.watch.is_none()
            && self.break_at.is_none()
            && !self.hotspot
            && self.aot_audit.is_none()
        {
            self.run_native_fast(max_steps, stop_on_frame);
            return;
        }
        // La cadenza della stampa diagnostica si sceglie con
        // SEGAGT_PROGRESS_EVERY: serve a isolare il punto in cui il boot
        // rallenta, non solo il milionesimo.
        let progress_every: u64 = std::env::var("SEGAGT_PROGRESS_EVERY")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|v| *v > 0)
            .unwrap_or(1_000_000);
        let mut last_mark = 0u64;
        // L'ARM7 gira a 22,6 MHz contro i 200 MHz dello SH-4: una sua
        // istruzione ogni nove dello SH-4 mantiene il clock dell'AICA
        // vicino a quello reale.
        let mut arm7_budget: u32 = 0;
        let mut last_print = std::time::Instant::now();
        let mut last_pc = 0u32;
        let mut stuck = 0u64;
        let can_idle_skip = self.idle_skip
            && self.watch.is_none()
            && self.break_at.is_none()
            && !self.hotspot
            && !irq_probe;
        while self.cpu.steps.saturating_sub(start_steps) < max_steps {
            // La stampa va prima delle uscite anticipate (chiamate BIOS e
            // interrupt): cosi' si vede anche quando il guest gira in un
            // ciclo che non passa mai dal dispatcher.
            let pc = self.cpu.pc;
            if progress {
                // La stampa esce anche a tempo scaduto: se il guest e' in un
                // ciclo lentissimo il contatore delle istruzioni non passa e
                // senza questo la diagnostica resta muta.
                let now = std::time::Instant::now();
                let elapsed = now.duration_since(last_print).as_secs_f64();
                let done = self.cpu.steps.saturating_sub(start_steps) / progress_every;
                if done != last_mark || elapsed >= 2.0 {
                    last_print = now;
                    last_mark = done;
                    let m = &self.cpu.mem;
                    let last_bios = self.bios.log.last().cloned().unwrap_or_default();
                    eprintln!(
                        "[prog] istruzioni={} pc=0x{:08x} frame={} vpos={} video_iters={} maple_iters={} maple_dma={} ta_pkgs={} holly_r={} holly_w={} irq={} istnrm=0x{:x} mdstar=0x{:08x} mdst=0x{:08x} bios={} blocchi={} | {}",
                        self.cpu.steps,
                        self.cpu.pc,
                        m.video.frame,
                        m.video.position,
                        m.stat_video_iters,
                        m.stat_maple_iters,
                        m.maple_dma_count,
                        m.stat_ta_pkgs,
                        m.stat_hw_reads,
                        m.stat_hw_writes,
                        m.irq_count,
                        m.istnrm,
                        m.regs.get(&0xA05F_6C04).copied().unwrap_or(0),
                        m.regs.get(&0xA05F_6C18).copied().unwrap_or(0),
                        self.bios.log.len(),
                        self.native_blocks,
                        last_bios
                    );
                }
            }
            if self.cpu.steps & 0xFFF == 0 {
                LAST_PC.store(pc, std::sync::atomic::Ordering::Relaxed);
                LAST_STAGE.store(1, std::sync::atomic::Ordering::Relaxed);
            }
            if pc >= dc::bios::TRAP_BASE && pc < dc::bios::TRAP_BASE + 20 {
                let bios_log_before = self.bios.log.len();
                if self.bios.dispatch(&mut self.cpu, &mut self.disc) {
                    for detail in self.bios.log.iter().skip(bios_log_before) {
                        self.events.push(BootEvent {
                            instruction: self.cpu.steps,
                            kind: "bios",
                            detail: detail.clone(),
                        });
                    }
                    if self.bios.system_reset {
                        self.stopped = Some("il gioco ha chiesto il riavvio al menu del BIOS".to_string());
                        return;
                    }
                    if let Some(audit) = self.aot_audit.as_mut() {
                        audit.need_block_lookup = true;
                        audit.last_ctrl_pc = pc;
                        audit.last_ctrl_op = crate::sh4::Op::Nop;
                    }
                    continue;
                }
            }
            // Holly IRL is delivered through the architectural SH-4 exception
            // path; the software table at VBR+0x200 is not an interrupt vector.
            let holly_irq = match self.cpu.mem.irq_level {
                6 => Some((6, 0x320, self.cpu.mem.irq_bit)),
                4 => Some((4, 0x360, self.cpu.mem.irq_bit)),
                2 => Some((2, 0x3A0, self.cpu.mem.irq_bit)),
                _ => None,
            };
            let tmu_irq = self.cpu.mem.tmu_interrupt();
            let selected_irq = match (holly_irq, tmu_irq) {
                (Some(holly), Some(tmu)) if tmu.1 > holly.0 => {
                    Some((tmu.1, tmu.0, None, Some((tmu.0 - 0x400) / 0x20)))
                }
                (Some((level, event, bit)), _) => Some((level, event, Some(bit), None)),
                (None, Some((event, level))) => {
                    Some((level, event, None, Some((event - 0x400) / 0x20)))
                }
                (None, None) => None,
            };
            if let Some((lvl, event, holly_bit, tmu_channel)) = selected_irq {
                let interrupted_pc = self.cpu.pc;
                LAST_STAGE.store(2, std::sync::atomic::Ordering::Relaxed);
                if self.cpu.enter_interrupt_event(lvl, event) {
                    self.cpu.mem.irq_active = holly_bit;
                    self.cpu.mem.irq_count += 1;
                    let detail = if let Some(channel) = tmu_channel {
                        format!(
                            "TMU channel {channel} level {lvl} INTEVT 0x{:03x} -> 0x{:08x} from PC 0x{interrupted_pc:08x}",
                            self.cpu.intevt(), self.cpu.pc
                        )
                    } else {
                        format!(
                            "IRQ level {lvl} bit {} INTEVT 0x{:03x} -> 0x{:08x} from PC 0x{interrupted_pc:08x}",
                            holly_bit.unwrap_or_default(), self.cpu.intevt(), self.cpu.pc
                        )
                    };
                    if self.cpu.mem.irq_log.len() < 60 {
                        self.cpu.mem.irq_log.push(detail.clone());
                    }
                    if self.events.len() < 512 {
                        self.events.push(BootEvent {
                            instruction: self.cpu.steps,
                            kind: "irq",
                            detail,
                        });
                    }
                    if let Some(audit) = self.aot_audit.as_mut() {
                        audit.need_block_lookup = true;
                        audit.last_ctrl_pc = interrupted_pc;
                        audit.last_ctrl_op = crate::sh4::Op::Nop;
                    }
                    continue;
                }
            }
            let audit_allows_skip = self
                .aot_audit
                .as_ref()
                .map(|audit| !audit.need_block_lookup && audit.has_block(pc))
                .unwrap_or(true);
            if can_idle_skip
                && audit_allows_skip
                && self.cpu.mem.idle_spin_loop_at(pc)
                && !self.cpu.mem.any_tmu_running()
                && (self.cpu.sr & (1 << 28)) == 0
                && ((self.cpu.sr >> 4) & 0xF) < 15
            {
                let remaining = max_steps.saturating_sub(self.cpu.steps.saturating_sub(start_steps));
                let jump = self.cpu.mem.video.steps_to_next_line().min(remaining) & !1;
                if jump > 1 {
                    self.cpu.steps = self.cpu.steps.wrapping_add(jump);
                    self.idle_skipped_steps = self.idle_skipped_steps.wrapping_add(jump);
                    self.cpu.mem.advance_skipped_instructions(jump);
                    let total_arm = arm7_budget as u64 + jump;
                    let arm_steps = total_arm / 9;
                    arm7_budget = (total_arm % 9) as u32;
                    self.arm7.advance_steps(&mut self.cpu.mem, arm_steps);
                    continue;
                }
            }
            if irq_probe {
                match pc {
                    0x8C14_6E0C => println!(
                        "IRQ_RETURN pc=0x{pc:08x} sr=0x{:08x} ssr=0x{:08x} rb={} r0=0x{:08x} r15=0x{:08x}",
                        self.cpu.sr, self.cpu.ssr, self.cpu.rb, self.cpu.r[0], self.cpu.r[15]
                    ),
                    0x8C01_259E => println!(
                        "IRQ_SAVE pc=0x{pc:08x} r0=0x{:08x} sp=0x{:08x}",
                        self.cpu.r[0], self.cpu.r[15]
                    ),
                    0x8C01_25AE => {
                        let sp = self.cpu.r[15];
                        let sp4 = self.cpu.mem.read32(sp.wrapping_add(4));
                        println!(
                            "IRQ_DISPATCH pc=0x{pc:08x} r0=0x{:08x} [sp+4]=0x{sp4:08x}",
                            self.cpu.r[0]
                        );
                    }
                    0x8C01_261C => println!(
                        "IRQ_MINUS102 pc=0x{pc:08x} sr=0x{:08x} rb={} r0=0x{:08x}",
                        self.cpu.sr, self.cpu.rb, self.cpu.r[0]
                    ),
                    0x8C14_9AA4 => println!("IRQ_RESET pc=0x{pc:08x}"),
                    _ => {}
                }
            }
            if let Some(bp) = self.break_at {
                if pc == bp {
                    self.stopped = Some(format!("punto di rottura a 0x{bp:08x}"));
                    return;
                }
            }
            if self.hotspot && self.cpu.steps % 64 == 0 {
                *self.hotspots.entry(pc).or_insert(0) += 1;
            }
            if !matches!(
                pc,
                0x0C00_0000..=0x0FFF_FFFF | 0x8C00_0000..=0x8FFF_FFFF | 0xAC00_0000..=0xAFFF_FFFF
            ) {
                self.stopped = Some(format!("PC fuori dalla RAM: 0x{pc:08x}"));
                return;
            }
            let before = self.watch.map(|a| self.cpu.mem.read32(a));
            let steps_before = self.cpu.steps;
            // WORKAROUND (Sega GT PAL EU 1.000): `0x8c042c7c` registers
            // `*0x8c5533b8 = 0x8c80ed60` at boot, then the splash teardown
            // (`0x8c0432dc`) frees `0x8c80ed60` via `syFree` without clearing
            // `*0x8c5533b8`. CRI Sofdec subsequently allocates that region for
            // the intro FMV Y-plane (`0x10..0x59` bytes). Return `0` directly
            // without mutating guest RAM when the table count is clearly bogus.
            if pc == 0x8c09_9184 {
                let base = self.cpu.mem.read32(0x8c55_33b8);
                if matches!(base, 0x0C00_0000..=0x0CFF_FFFF | 0x8C00_0000..=0x8CFF_FFFF)
                    && self.cpu.mem.read32(base.wrapping_add(4)) > 0x1_0000
                {
                    self.cpu.r[0] = 0;
                    self.cpu.pc = self.cpu.pr;
                    self.cpu.mem.pc = self.cpu.pr;
                    continue;
                }
            }
            self.recent.push(pc);
            match if native { self.cpu.aot_block(pc) } else { None } {
                Some((f, entry)) => {
                    self.cpu.pc = entry;
                    self.cpu.mem.pc = entry;
                    f(&mut self.cpu);
                    self.native_blocks += 1;
                    if let Some(missing_pc) = self.cpu.aot_fault.take() {
                        self.cpu.pc = missing_pc;
                        self.stopped = Some(format!("AOT call reached untranslated guest PC 0x{missing_pc:08x}"));
                        return;
                    }
                }
                None => {
                    if let Some(reason) = untranslated_native_reason(native, pc) {
                        self.stopped = Some(reason);
                        return;
                    }
                    if let Some(audit) = self.aot_audit.as_mut() {
                        audit.observe_step(pc, self.cpu.steps, &mut self.cpu.mem);
                    }
                    self.cpu.step();
                    self.cpu.mem.tick_video(1);
                }
            }
            let elapsed = self.cpu.steps.saturating_sub(steps_before);
            let arm7_total = arm7_budget as u64 + elapsed;
            self.arm7.advance_steps(&mut self.cpu.mem, arm7_total / 9);
            arm7_budget = (arm7_total % 9) as u32;
            if stop_on_frame
                && (self.cpu.mem.render_count != start_renders
                    || self.cpu.mem.video.frame != start_vframe)
            {
                return;
            }
            if self.sp_low.is_none() && self.cpu.r[15] < 0x8C00_C000 {
                self.sp_low = Some((pc, self.cpu.r[15]));
            }
            if self.bad_pr.is_none() {
                let pr = self.cpu.pr;
                let in_ram = matches!(pr, 0x0C00_0000..=0x0FFF_FFFF | 0x8C00_0000..=0x8FFF_FFFF | 0xAC00_0000..=0xAFFF_FFFF);
                if pr != 0 && !in_ram {
                    self.bad_pr = Some((pc, pr, self.cpu.r[15]));
                }
            }
            if let (Some(a), Some(before)) = (self.watch, before) {
                let now = self.cpu.mem.read32(a);
                if now != before && self.watch_hits.len() < 20 {
                    self.watch_hits.push((pc, now, self.cpu.pr));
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

    /// High-throughput native AOT execution loop for normal gameplay (no
    /// probes, breakpoints, or watchpoints). Uses the direct P1 dispatch slice
    /// without `OnceLock` indirection and batches ARM7 stepping.
    fn run_native_fast(&mut self, max_steps: u64, stop_on_frame: bool) {
        let start_steps = self.cpu.steps;
        let start_vframe = self.cpu.mem.video.frame;
        let p1 = crate::gen::p1_table();
        let p1_bytes = (p1.len() as u32).saturating_mul(2);
        let mut arm7_pending_sh4: u64 = 0;
        let mut last_pc = 0u32;
        let mut stuck = 0u64;

        while self.cpu.steps.saturating_sub(start_steps) < max_steps {
            let pc = self.cpu.pc;
            if pc >= dc::bios::TRAP_BASE && pc < dc::bios::TRAP_BASE + 20 {
                let bios_log_before = self.bios.log.len();
                if self.bios.dispatch(&mut self.cpu, &mut self.disc) {
                    for detail in self.bios.log.iter().skip(bios_log_before) {
                        if self.events.len() < 512 {
                            self.events.push(BootEvent {
                                instruction: self.cpu.steps,
                                kind: "bios",
                                detail: detail.clone(),
                            });
                        }
                    }
                    if self.bios.system_reset {
                        self.stopped = Some("il gioco ha chiesto il riavvio al menu del BIOS".to_string());
                        break;
                    }
                    continue;
                }
            }
            if self.cpu.mem.irq_pending() {
                let holly_irq = match self.cpu.mem.irq_level {
                    6 => Some((6, 0x320, self.cpu.mem.irq_bit)),
                    4 => Some((4, 0x360, self.cpu.mem.irq_bit)),
                    2 => Some((2, 0x3A0, self.cpu.mem.irq_bit)),
                    _ => None,
                };
                let tmu_irq = self.cpu.mem.tmu_interrupt();
                let selected_irq = match (holly_irq, tmu_irq) {
                    (Some(holly), Some(tmu)) if tmu.1 > holly.0 => {
                        Some((tmu.1, tmu.0, None, Some((tmu.0 - 0x400) / 0x20)))
                    }
                    (Some((level, event, bit)), _) => Some((level, event, Some(bit), None)),
                    (None, Some((event, level))) => {
                        Some((level, event, None, Some((event - 0x400) / 0x20)))
                    }
                    (None, None) => None,
                };
                if let Some((lvl, event, holly_bit, tmu_channel)) = selected_irq {
                    let interrupted_pc = self.cpu.pc;
                    if self.cpu.enter_interrupt_event(lvl, event) {
                        self.cpu.mem.irq_active = holly_bit;
                        self.cpu.mem.irq_count += 1;
                        if self.cpu.mem.irq_log.len() < 60 || self.events.len() < 512 {
                            let detail = if let Some(channel) = tmu_channel {
                                format!(
                                    "TMU channel {channel} level {lvl} INTEVT 0x{:03x} -> 0x{:08x} from PC 0x{interrupted_pc:08x}",
                                    self.cpu.intevt(), self.cpu.pc
                                )
                            } else {
                                format!(
                                    "IRQ level {lvl} bit {} INTEVT 0x{:03x} -> 0x{:08x} from PC 0x{interrupted_pc:08x}",
                                    holly_bit.unwrap_or_default(), self.cpu.intevt(), self.cpu.pc
                                )
                            };
                            if self.cpu.mem.irq_log.len() < 60 {
                                self.cpu.mem.irq_log.push(detail.clone());
                            }
                            if self.events.len() < 512 {
                                self.events.push(BootEvent {
                                    instruction: self.cpu.steps,
                                    kind: "irq",
                                    detail,
                                });
                            }
                        }
                        continue;
                    }
                }
            }
            if self.idle_skip
                && !self.cpu.mem.any_tmu_running()
                && (self.cpu.sr & (1 << 28)) == 0
                && ((self.cpu.sr >> 4) & 0xF) < 15
                && self.cpu.mem.idle_spin_loop_at(pc)
            {
                let remaining = max_steps.saturating_sub(self.cpu.steps.saturating_sub(start_steps));
                let jump = self.cpu.mem.video.steps_to_next_line().min(remaining) & !1;
                if jump > 1 {
                    self.cpu.steps = self.cpu.steps.wrapping_add(jump);
                    self.idle_skipped_steps = self.idle_skipped_steps.wrapping_add(jump);
                    self.cpu.mem.advance_skipped_instructions(jump);
                    arm7_pending_sh4 += jump;
                    if arm7_pending_sh4 >= 256 {
                        self.arm7.advance_steps(&mut self.cpu.mem, arm7_pending_sh4 / 9);
                        arm7_pending_sh4 %= 9;
                    }
                    continue;
                }
            }

            let off = pc.wrapping_sub(0x8C00_0000);
            let target = if (off & 1) == 0 && off < p1_bytes {
                p1[(off >> 1) as usize].map(|f| (f, pc))
            } else {
                if !matches!(
                    pc,
                    0x0C00_0000..=0x0FFF_FFFF | 0x8C00_0000..=0x8FFF_FFFF | 0xAC00_0000..=0xAFFF_FFFF
                ) {
                    self.stopped = Some(format!("PC fuori dalla RAM: 0x{pc:08x}"));
                    break;
                }
                self.cpu.aot_block(pc)
            };

            let Some((f, entry)) = target else {
                if let Some(reason) = untranslated_native_reason(true, pc) {
                    self.stopped = Some(reason);
                }
                break;
            };

            let steps_before = self.cpu.steps;
            // WORKAROUND (Sega GT PAL EU 1.000): `0x8c042c7c` registers
            // `*0x8c5533b8 = 0x8c80ed60` at boot, then the splash teardown
            // (`0x8c0432dc`) frees `0x8c80ed60` via `syFree` without clearing
            // `*0x8c5533b8`. CRI Sofdec subsequently allocates that region for
            // the intro FMV Y-plane (`0x10..0x59` bytes). Return `0` directly
            // without mutating guest RAM when the table count is clearly bogus.
            if pc == 0x8c09_9184 {
                let base = self.cpu.mem.read32(0x8c55_33b8);
                if matches!(base, 0x0C00_0000..=0x0CFF_FFFF | 0x8C00_0000..=0x8CFF_FFFF)
                    && self.cpu.mem.read32(base.wrapping_add(4)) > 0x1_0000
                {
                    self.cpu.r[0] = 0;
                    self.cpu.pc = self.cpu.pr;
                    self.cpu.mem.pc = self.cpu.pr;
                    continue;
                }
            }
            self.recent.push(pc);
            self.cpu.pc = entry;
            self.cpu.mem.pc = entry;
            f(&mut self.cpu);
            self.native_blocks += 1;
            if let Some(missing_pc) = self.cpu.aot_fault.take() {
                self.cpu.pc = missing_pc;
                self.stopped = Some(format!("AOT call reached untranslated guest PC 0x{missing_pc:08x}"));
                break;
            }
            arm7_pending_sh4 += self.cpu.steps.saturating_sub(steps_before);
            if arm7_pending_sh4 >= 256 {
                self.arm7.advance_steps(&mut self.cpu.mem, arm7_pending_sh4 / 9);
                arm7_pending_sh4 %= 9;
            }
            // One host loop per guest video frame (VBlank). Stopping on every
            // TA render too split a 50 Hz frame into two host loops, so a
            // 60 Hz VSync present capped the game at ~60% speed. The latest
            // render is still the one presented.
            if stop_on_frame && self.cpu.mem.video.frame != start_vframe {
                break;
            }
            if self.cpu.pc == last_pc {
                stuck += 1;
                if stuck > 5_000_000 {
                    self.stopped = Some(format!("ciclo stretto a 0x{:08x}", self.cpu.pc));
                    break;
                }
            } else {
                stuck = 0;
                last_pc = self.cpu.pc;
            }
        }
        if arm7_pending_sh4 >= 9 {
            self.arm7.advance_steps(&mut self.cpu.mem, arm7_pending_sh4 / 9);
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
            let tail: Vec<String> = self
                .recent
                .iter()
                .map(|a| format!("0x{a:08x}"))
                .collect();
            lines.push(format!("Ultimi indirizzi: {}", tail.join(" ")));
            if let Some((pc, sp)) = self.sp_low {
                lines.push(format!("Pila sotto la base: da 0x{pc:08x} R15=0x{sp:08x}"));
            }
            if let Some((pc, pr, sp)) = self.bad_pr {
                lines.push(format!("PR fuori dalla RAM: da 0x{pc:08x} PR=0x{pr:08x} SP=0x{sp:08x}"));
            }
        } else {
            lines.push("In esecuzione".to_string());
        }
        lines
    }
}

#[cfg(test)]
mod native_mode_tests {
    use super::{check_guest_image_fits, untranslated_native_reason};

    #[test]
    fn guest_image_must_fit_inside_guest_ram() {
        assert!(check_guest_image_fits(0x1000, 0x100, 0xF00).is_ok());
        assert!(check_guest_image_fits(0x1000, 0x100, 0xF01).is_err());
        assert!(check_guest_image_fits(0x1000, 0x1000, 1).is_err());
    }

    #[cfg(segagt_game_module)]
    #[test]
    fn native_dispatch_miss_does_not_execute_guest_nop() {
        if !crate::gen::is_compiled() {
            return;
        }
        let pc = 0x8cff_fff0;
        assert!(crate::gen::lookup(pc).is_none());
        let mut cpu = crate::dc::Cpu::new();
        cpu.pc = pc;
        cpu.mem.write16(pc, 0x0009);
        let mut game = super::Game {
            cpu, arm7: crate::dc::arm7::Arm7::new(), bios: crate::dc::bios::Bios::new(),
            disc: crate::disc::Disc::open("Cargo.toml").unwrap(),
            entry: pc, program_sha256: env!("SEGAGT_GAME_STAMP").into(),
            stopped: None, watch: None, watch_hits: Vec::new(), native_blocks: 0,
            events: Vec::new(), recent: Default::default(), bad_pr: None, sp_low: None,
            frame: None,
            hotspots: Default::default(), hotspot: false, break_at: None,
            idle_skip: false, idle_skipped_steps: 0, aot_audit: None,
        };
        game.run_native(1);
        assert_eq!(game.cpu.steps, 0);
        assert_eq!(game.cpu.pc, pc);
        assert_eq!(game.stopped, untranslated_native_reason(true, pc));
    }

    #[test]
    fn native_runner_stops_instead_of_interpreting_untranslated_pc() {
        assert_eq!(
            untranslated_native_reason(true, 0x8C01_2340).as_deref(),
            Some("AOT block not compiled for guest PC 0x8c012340")
        );
    }

    #[test]
    fn interpreter_diagnostic_keeps_untranslated_pc_available() {
        assert_eq!(untranslated_native_reason(false, 0x8C01_2340), None);
    }

    #[test]
    fn idle_skip_fast_forwards_exact_readonly_spin_loop() {
        // Side-effect-free SH-4 loop: NOP; BRA PC (0xAFFD); NOP
        let pc = 0x8C01_0000u32;
        let mut cpu = crate::dc::Cpu::new();
        cpu.pc = pc;
        cpu.sr = 0x4000_0000; // MD=1, BL=0, IMASK=0
        cpu.mem.write16(pc, 0x0009); // nop
        cpu.mem.write16(pc + 2, 0xAFFD); // bra pc (pc+2+4 + (-3)*2 = pc)
        cpu.mem.write16(pc + 4, 0x0009); // nop delay slot
        let mut game = super::Game {
            cpu,
            arm7: crate::dc::arm7::Arm7::new(),
            bios: crate::dc::bios::Bios::new(),
            disc: crate::disc::Disc::open("Cargo.toml").unwrap(),
            entry: pc,
            program_sha256: String::new(),
            stopped: None,
            watch: None,
            watch_hits: Vec::new(),
            native_blocks: 0,
            events: Vec::new(),
            recent: Default::default(),
            bad_pr: None,
            sp_low: None,
            frame: None,
            hotspots: Default::default(),
            hotspot: false,
            break_at: None,
            idle_skip: true,
            idle_skipped_steps: 0,
            aot_audit: None,
        };
        game.run(4_000_000);
        assert!(game.idle_skipped_steps > 3_500_000, "expected fast-forward, got {}", game.idle_skipped_steps);
        assert_eq!(game.cpu.mem.video.frame, 1);
    }

    #[test]
    fn idle_skip_does_not_fire_when_loop_writes_ram() {
        // Loop that writes to RAM: MOV.L R0, @R1 (0x2102); BRA -2 (0xAFFD); NOP
        let pc = 0x8C01_0000u32;
        let mut cpu = crate::dc::Cpu::new();
        cpu.pc = pc;
        cpu.sr = 0x4000_0000;
        cpu.r[1] = 0x8C02_0000;
        cpu.mem.write16(pc, 0x2102); // mov.l r0, @r1
        cpu.mem.write16(pc + 2, 0xAFFD); // bra pc
        cpu.mem.write16(pc + 4, 0x0009); // nop
        let mut game = super::Game {
            cpu,
            arm7: crate::dc::arm7::Arm7::new(),
            bios: crate::dc::bios::Bios::new(),
            disc: crate::disc::Disc::open("Cargo.toml").unwrap(),
            entry: pc,
            program_sha256: String::new(),
            stopped: None,
            watch: None,
            watch_hits: Vec::new(),
            native_blocks: 0,
            events: Vec::new(),
            recent: Default::default(),
            bad_pr: None,
            sp_low: None,
            frame: None,
            hotspots: Default::default(),
            hotspot: false,
            break_at: None,
            idle_skip: true,
            idle_skipped_steps: 0,
            aot_audit: None,
        };
        game.run(500);
        assert_eq!(game.idle_skipped_steps, 0);
    }

    #[test]
    fn aot_audit_records_missing_entry_and_unemitted_op_without_internal_branch_spam() {
        // 0x8c01_0000: JSR @R1 (0x410B); NOP (0x0009); BRA 0x8c01_0004 (0xAFFE); NOP
        // 0x8c01_0010 (not in known_blocks):
        //   0x8c01_0010: DT R0 (0x4010)
        //   0x8c01_0012: BF 0x8c01_0010 (0x8BFD)  <- internal loop must NOT be flagged
        //   0x8c01_0014: Unknown (0xFFFF)         <- unemitted op
        //   0x8c01_0016: RTS (0x000B)
        //   0x8c01_0018: NOP (0x0009)
        let base = 0x8C01_0000u32;
        let words: [u16; 13] = [
            0x410B, 0x0009, 0xAFFE, 0x0009, 0x0009, 0x0009, 0x0009, 0x0009,
            0x4010, 0x8BFD, 0xFFFF, 0x000B, 0x0009,
        ];
        let image: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut cpu = crate::dc::Cpu::new();
        cpu.pc = base;
        cpu.sr = 0x4000_00F0;
        cpu.r[0] = 3;
        cpu.r[1] = base + 0x10;
        cpu.mem.ram[0x1_0000..0x1_0000 + image.len()].copy_from_slice(&image);
        let mut known = std::collections::HashSet::new();
        known.insert(base);
        known.insert(base + 4);
        let mut game = super::Game {
            cpu,
            arm7: crate::dc::arm7::Arm7::new(),
            bios: crate::dc::bios::Bios::new(),
            disc: crate::disc::Disc::open("Cargo.toml").unwrap(),
            entry: base,
            program_sha256: String::new(),
            stopped: None,
            watch: None,
            watch_hits: Vec::new(),
            native_blocks: 0,
            events: Vec::new(),
            recent: Default::default(),
            bad_pr: None,
            sp_low: None,
            frame: None,
            hotspots: Default::default(),
            hotspot: false,
            break_at: None,
            idle_skip: false,
            idle_skipped_steps: 0,
            aot_audit: Some(super::AotAudit::new(image, known, Default::default())),
        };
        game.run(20);
        let audit = game.aot_audit.as_ref().unwrap();
        assert_eq!(audit.missing_entries.len(), 1, "{:?}", audit.missing_entries.keys().collect::<Vec<_>>());
        let entry = &audit.missing_entries[&(base + 0x10)];
        assert_eq!(entry.caller_pc, base);
        assert_eq!(entry.caller_op, crate::sh4::Op::Jsr);
        assert!(entry.in_image);
        assert!(audit.unemitted_ops.contains_key("Unknown"), "{:?}", audit.unemitted_ops.keys().collect::<Vec<_>>());
    }

    #[test]
    fn idle_skip_does_not_fire_when_loop_mutates_registers() {
        // Counted register-only loop: DT R0 (0x4010); BF -2 (0x8BFD)
        let pc = 0x8C01_0000u32;
        let mut cpu = crate::dc::Cpu::new();
        cpu.pc = pc;
        cpu.sr = 0x4000_0000;
        cpu.r[0] = 200;
        cpu.mem.write16(pc, 0x4010); // dt r0
        cpu.mem.write16(pc + 2, 0x8BFD); // bf pc (pc+2+4 + (-3)*2 = pc)
        let mut game = super::Game {
            cpu,
            arm7: crate::dc::arm7::Arm7::new(),
            bios: crate::dc::bios::Bios::new(),
            disc: crate::disc::Disc::open("Cargo.toml").unwrap(),
            entry: pc,
            program_sha256: String::new(),
            stopped: None,
            watch: None,
            watch_hits: Vec::new(),
            native_blocks: 0,
            events: Vec::new(),
            recent: Default::default(),
            bad_pr: None,
            sp_low: None,
            frame: None,
            hotspots: Default::default(),
            hotspot: false,
            break_at: None,
            idle_skip: true,
            idle_skipped_steps: 0,
            aot_audit: None,
        };
        game.run(400);
        assert_eq!(game.idle_skipped_steps, 0);
        assert_eq!(game.cpu.r[0], 0);
    }
}
