impl Memory {
    #[cold]
    #[inline(never)]
    fn read8_slow(&mut self, addr: u32) -> u8 {
        let a = addr & 0xFFFF_FFFF;
        if Self::is_oc_address_array(a) {
            return 0;
        }
        if Self::is_store_queue(a) {
            return self.sq[(a & 0x3F) as usize];
        }
        if let Some(o) = Self::vram_offset(a) {
            return self.vram[o];
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            let v = self.aica_regs.read(o as u32, 1) as u8;
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(o) = Self::aica_offset(a) {
            let v = self.aica[o];
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(off) = Self::g2_offset(a) {
            let v = self.g2_read(off, 1) as u8;
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(value) = self.ccn_read(a) {
            return (value >> ((a & 3) * 8)) as u8;
        }
        let phys = a & 0x1FFF_FFFF;
        if let Some(v) = self.tmu_read(phys & !3) {
            let b = (v >> ((phys & 3) * 8)) as u8;
            self.note_hw(a, false, b as u32);
            return b;
        }
        if let Some(v) = self.rtc_read(phys) {
            let b = (v >> ((phys & 3) * 8)) as u8;
            self.note_hw(a, false, b as u32);
            return b;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            let v = self.ata.read8(phys);
            self.note_hw(a, false, v as u32);
            return v;
        }
        self.note_access(a, false, 0);
        (self.regs.get(&(a & !3)).copied().unwrap_or(0) >> ((a & 3) * 8)) as u8
    }

    #[inline(always)]
    pub fn read16(&mut self, addr: u32) -> u16 {
        let a = addr & !1;
        if let Some(o) = Self::ram_offset(a) {
            return u16::from_le_bytes([self.ram[o], self.ram[o + 1]]);
        }
        self.read16_slow(a)
    }

    #[cold]
    #[inline(never)]
    fn read16_slow(&mut self, a: u32) -> u16 {
        if Self::is_oc_address_array(a) {
            return 0;
        }
        if Self::is_store_queue(a) {
            let o = (a & 0x3E) as usize;
            return u16::from_le_bytes([self.sq[o], self.sq[o + 1]]);
        }
        if let Some(o) = Self::vram_offset(a) {
            return u16::from_le_bytes([self.vram[o], self.vram[o + 1]]);
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            let v = self.aica_regs.read(o as u32, 2) as u16;
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(o) = Self::aica_offset(a) {
            let v = u16::from_le_bytes([self.aica[o], self.aica[o + 1]]);
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(off) = Self::g2_offset(a) {
            let v = self.g2_read(off, 2) as u16;
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(value) = self.ccn_read(a) {
            return (value >> ((a & 2) * 8)) as u16;
        }
        let phys = a & 0x1FFF_FFFF;
        if let Some(v) = self.tmu_read(phys & !3) {
            let w = (v >> ((phys & 2) * 8)) as u16;
            self.note_hw(a, false, w as u32);
            return w;
        }
        if let Some(v) = self.rtc_read(phys) {
            let w = (v >> ((phys & 2) * 8)) as u16;
            self.note_hw(a, false, w as u32);
            return w;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            let v = self.ata.read16(phys);
            self.note_hw(a, false, v as u32);
            return v;
        }
        self.note_access(a, false, 0);
        (self.regs.get(&(a & !3)).copied().unwrap_or(0) >> ((a & 2) * 8)) as u16
    }

    #[inline(always)]
    pub fn read32(&mut self, addr: u32) -> u32 {
        let a = addr & !3;
        if let Some(o) = Self::ram_offset(a) {
            let b = &self.ram[o..o + 4];
            return u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }
        self.read32_slow(a)
    }

    #[cold]
    #[inline(never)]
    fn read32_slow(&mut self, a: u32) -> u32 {
        if Self::is_oc_address_array(a) {
            return 0;
        }
        if Self::is_store_queue(a) {
            let o = (a & 0x3C) as usize;
            return u32::from_le_bytes([self.sq[o], self.sq[o + 1], self.sq[o + 2], self.sq[o + 3]]);
        }
        if let Some(v) = self.qacr_read(a) {
            return v;
        }
        if let Some(o) = Self::vram_offset(a) {
            return u32::from_le_bytes([self.vram[o], self.vram[o + 1], self.vram[o + 2], self.vram[o + 3]]);
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            let v = self.aica_regs.read(o as u32, 4);
            self.note_hw(a, false, v);
            return v;
        }
        if let Some(o) = Self::aica_offset(a) {
            let v = u32::from_le_bytes([self.aica[o], self.aica[o + 1], self.aica[o + 2], self.aica[o + 3]]);
            self.note_hw(a, false, v);
            return v;
        }
        if let Some(off) = Self::g2_offset(a) {
            let v = self.g2_read(off, 4);
            self.note_hw(a, false, v);
            return v;
        }
        let phys = a & 0x1FFF_FFFF;
        if let Some(v) = self.rtc_read(phys) {
            self.note_hw(a, false, v);
            return v;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            let v = self.ata.read32(phys);
            self.note_hw(a, false, v);
            return v;
        }
        if let Some(v) = self.tmu_read(phys) {
            self.note_hw(a, false, v);
            return v;
        }
        if let Some(value) = self.ccn_read(a) {
            return value;
        }
        match phys {
            0x005F_8148 => {
                self.note_hw(a, false, self.yuv_tex_base);
                return self.yuv_tex_base;
            }
            0x005F_814C => {
                self.note_hw(a, false, self.yuv_tex_ctrl);
                return self.yuv_tex_ctrl;
            }
            0x005F_8150 => {
                self.note_hw(a, false, self.yuv_tex_cnt);
                return self.yuv_tex_cnt;
            }
            _ => {}
        }
        // PowerVR2: identificativo e revisione del chip. Il gioco li legge
        // all'avvio (0x8C1A8376) e considera valida solo una GPU con ID >= 17;
        // senza, resta nello stato 5 e non arriva al menu. Valori come nel
        // riferimento dcrecomp (include/hal/dc_hardware.c), non inventati.
        if phys == 0x005F_8000 {
            self.note_hw(a, false, 0x17FD_11DB);
            return 0x17FD_11DB;
        }
        if phys == 0x005F_8004 {
            self.note_hw(a, false, 0x11);
            return 0x0000_0011;
        }
        // SPG_STATUS (0x005F809C) e SYNC_STAT (0xA05F810C): riga di scansione
        // nei 10 bit bassi, parita' del campo e stato di blanking. Il gioco
        // aspetta qui il cambio di riga per sincronizzarsi sui frame.
        if phys == 0x005F_809C || phys == 0x005F_810C {
            // In polling la riga non cambierebbe da sola: su hardware il guest
            // brucia un frame di cicli aspettando, qui si avanza il clock video
            // di una riga per lettura. La sequenza di righe vista dal guest
            // resta identica, ma il conteggio istruzioni non si trascina (come
            // le idle_wait dichiarate in dc-recomp).
            let idx = usize::from(phys == 0x005F_810C);
            self.poll_step(idx);
            let s = self.video.status();
            self.note_hw(a, false, s);
            return s;
        }
        // SB_SBREV: revisione del system bus. La console su cui gira il gioco
        // è una revisione recente (>= 10): la versione 11 fa saltare la
        // ri-inizializzazione video per i bus vecchi.
        if phys == 0x005F_689C {
            self.note_hw(a, false, 0x0B);
            return 0x0B;
        }
        // Il guest aspetta un interrupt (di solito il vertical blank) in
        // polling: se non c'e' niente in attesa si avanza il clock video di una
        // riga per lettura, come per SPG_STATUS.
        if phys == 0x005F_6900
            && self.istnrm_cleared != 0
            && (self.istnrm & self.istnrm_cleared) == 0
        {
            self.poll_step(2);
        }
        if let Some(v) = self.holly_int_read(phys) {
            self.note_hw(a, false, v);
            return v;
        }
        // Spazio libero nella FIFO della TA (in byte); il gioco lo interroga
        // prima di accodare comandi.
        if phys == 0x005F_6880 {
            self.note_hw(a, false, 0x2000);
            return 0x2000;
        }
        // SB_FFST: stato delle FIFO del G2. Bit 0 = richiesta di trasferimento
        // dell'AICA: 0 significa FIFO vuota (Sega PCW 8.4.1). L'oracolo
        // Flycast restituisce sempre 0: con 1 il gioco resta fermo in attesa
        // che una FIFO che non emuliamo si svuoti.
        if phys == 0x005F_688C {
            self.note_hw(a, false, 0x0);
            return 0x0;
        }
        if phys & 0x1FFF_0000 == 0x005F_0000 {
            self.note_holly(a, false, 0);
        }
        self.note_access(a, false, 0);
        self.regs.get(&a).copied().unwrap_or(0)
    }

    #[inline(always)]
    pub fn write8(&mut self, addr: u32, v: u8) {
        if let Some(o) = Self::ram_offset(addr) {
            self.ram[o] = v;
            return;
        }
        self.write8_slow(addr, v);
    }

    #[cold]
    #[inline(never)]
    fn write8_slow(&mut self, addr: u32, v: u8) {
        let a = addr & 0xFFFF_FFFF;
        if Self::is_oc_address_array(a) {
            return;
        }
        if Self::is_store_queue(a) {
            self.sq[(a & 0x3F) as usize] = v;
            return;
        }
        if let Some(o) = Self::vram_offset(a) {
            self.vram[o] = v;
            self.mark_vram_dirty(o);
            return;
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            self.aica_write(o as u32, 1, v as u32);
            self.note_hw(a, true, v as u32);
            return;
        }
        if let Some(o) = Self::aica_offset(a) {
            self.aica[o] = v;
            self.note_hw(a, true, v as u32);
            return;
        }
        if let Some(off) = Self::g2_offset(a) {
            self.g2.write(off, 1, v as u32);
            self.note_hw(a, true, v as u32);
            self.g2_run();
            return;
        }
        if self.ccn_write(a, v as u32, 0xFF, (a & 3) * 8) {
            return;
        }
        let phys = a & 0x1FFF_FFFF;
        let reg_phys = phys & !3;
        if let Some(cur) = self.tmu_read(reg_phys) {
            let shift = (phys & 3) * 8;
            let next = (cur & !(0xFFu32 << shift)) | ((v as u32) << shift);
            self.tmu_write(reg_phys, next);
            self.note_hw(a, true, v as u32);
            return;
        }
        if self.rtc_write(phys, (v as u32) << ((phys & 3) * 8)) {
            self.note_hw(a, true, v as u32);
            return;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            self.ata.write8(phys, v);
            self.note_hw(a, true, v as u32);
            return;
        }
        self.note_access(a, true, v as u32);
        let base = a & !3;
        let cur = self.regs.get(&base).copied().unwrap_or(0);
        let shift = (a & 3) * 8;
        let mask = !(0xFFu32 << shift);
        self.regs.insert(base, (cur & mask) | ((v as u32) << shift));
        if (0x005F_9000..0x005F_A000).contains(&phys) {
            self.pal_gen = self.pal_gen.wrapping_add(1);
        }
        self.note_spg_write(a);
        self.maple_write(base);
    }

    #[inline(always)]
    pub fn write16(&mut self, addr: u32, v: u16) {
        let a = addr & !1;
        if let Some(o) = Self::ram_offset(a) {
            self.ram[o..o + 2].copy_from_slice(&v.to_le_bytes());
            return;
        }
        self.write16_slow(a, v);
    }

    #[cold]
    #[inline(never)]
    fn write16_slow(&mut self, a: u32, v: u16) {
        if Self::is_oc_address_array(a) {
            return;
        }
        if Self::is_store_queue(a) {
            let o = (a & 0x3E) as usize;
            self.sq[o..o + 2].copy_from_slice(&v.to_le_bytes());
            return;
        }
        if let Some(o) = Self::vram_offset(a) {
            self.vram[o..o + 2].copy_from_slice(&v.to_le_bytes());
            self.mark_vram_range_dirty(o, 2);
            return;
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            self.aica_write(o as u32, 2, v as u32);
            self.note_hw(a, true, v as u32);
            return;
        }
        if let Some(o) = Self::aica_offset(a) {
            self.aica[o..o + 2].copy_from_slice(&v.to_le_bytes());
            self.note_hw(a, true, v as u32);
            return;
        }
        if let Some(off) = Self::g2_offset(a) {
            self.g2.write(off, 2, v as u32);
            self.note_hw(a, true, v as u32);
            self.g2_run();
            return;
        }
        if self.ccn_write(a, v as u32, 0xFFFF, (a & 2) * 8) {
            return;
        }
        let phys = a & 0x1FFF_FFFF;
        let reg_phys = phys & !3;
        if let Some(cur) = self.tmu_read(reg_phys) {
            let shift = (phys & 2) * 8;
            let next = (cur & !(0xFFFFu32 << shift)) | ((v as u32) << shift);
            self.tmu_write(reg_phys, next);
            self.note_hw(a, true, v as u32);
            return;
        }
        if self.rtc_write(phys, (v as u32) << ((phys & 2) * 8)) {
            self.note_hw(a, true, v as u32);
            return;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            self.ata.write16(phys, v);
            self.note_hw(a, true, v as u32);
            return;
        }
        self.note_access(a, true, v as u32);
        let base = a & !3;
        let cur = self.regs.get(&base).copied().unwrap_or(0);
        let shift = (a & 2) * 8;
        let mask = !(0xFFFFu32 << shift);
        self.regs.insert(base, (cur & mask) | ((v as u32) << shift));
        if (0x005F_9000..0x005F_A000).contains(&phys) {
            self.pal_gen = self.pal_gen.wrapping_add(1);
        }
        if (a & 0x1FFF_0000) == 0x005F_0000 && self.pvr_writes.len() < 200 {
            self.pvr_writes.push((a, v as u32));
        }
        self.note_spg_write(a);
        self.maple_write(base);
    }

    #[inline(always)]
    pub fn write32(&mut self, addr: u32, v: u32) {
        let a = addr & !3;
        if let Some(o) = Self::ram_offset(a) {
            self.ram[o..o + 4].copy_from_slice(&v.to_le_bytes());
            return;
        }
        self.write32_slow(a, v);
    }

}
