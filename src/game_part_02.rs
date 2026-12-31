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

}
