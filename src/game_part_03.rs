impl Game {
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
