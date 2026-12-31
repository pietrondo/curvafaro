impl Memory {
    /// Scrive un registro di stato/maschera degli interrupt Holly.
    fn holly_int_write(&mut self, phys: u32, v: u32) -> bool {
        match phys {
            // scrivere 1 cancella il bit di stato
            0x005F_6900 => {
                self.istnrm &= !v;
                self.istnrm_cleared = v;
                self.recalc_irq();
            }
            // ISTEXT non si cancella scrivendo (lo fa il dispositivo)
            0x005F_6904 => {}
            0x005F_6908 => {
                self.isterr &= !v;
                self.recalc_irq();
            }
            0x005F_6910 => self.iml2nrm = v,
            0x005F_6914 => self.iml2ext = v,
            0x005F_6918 => self.iml2err = v,
            0x005F_6920 => self.iml4nrm = v,
            0x005F_6924 => self.iml4ext = v,
            0x005F_6928 => self.iml4err = v,
            0x005F_6930 => self.iml6nrm = v,
            0x005F_6934 => self.iml6ext = v,
            0x005F_6938 => self.iml6err = v,
            _ => return false,
        }
        self.recalc_irq();
        true
    }

    /// Se il gioco ha abilitato il trigger di vblank, esegue il Maple DMA.
    fn maple_vblank(&mut self) {
        let reg = |m: &Memory, a: u32| m.regs.get(&a).copied().unwrap_or(0);
        if reg(self, 0xA05F_6C14) & 1 != 0 && reg(self, 0xA05F_6C10) == 1 {
            self.maple_dma();
        }
    }

    /// Scrittura nella finestra dei registri Maple: il gioco avvia il DMA
    /// scrivendo SB_MDST (0xA05F6C18).
    fn maple_write(&mut self, addr: u32) {
        let a = addr & 0x1FFF_FFFF;
        if !(0x005F_6C00..=0x005F_6CFF).contains(&a) {
            return;
        }
        if self.maple_log.len() < 40 {
            let v = self.regs.get(&(addr & !3)).copied().unwrap_or(0);
            self.maple_log.push(format!("w 0x{a:08x} = 0x{v:08x}"));
        }
        if a == 0x005F_6C18 {
            let start = self.regs.get(&0xA05F_6C18).copied().unwrap_or(0);
            let enable = self.regs.get(&0xA05F_6C14).copied().unwrap_or(0);
            if start & 1 != 0 && enable & 1 != 0 {
                self.maple_dma();
            }
        }
    }

    /// Esegue la tabella comandi puntata da SB_MDSTAR e scrive le risposte
    /// dei dispositivi. Formato: header1, indirizzo risposta, frame comando.
    fn maple_dma(&mut self) {
        let mut addr = self.regs.get(&0xA05F_6C04).copied().unwrap_or(0) & 0x1FFF_FFE0;
        if addr == 0 {
            return;
        }
        loop {
            self.stat_maple_iters += 1;
            let header = self.read32(addr);
            let dest = self.read32(addr.wrapping_add(4)) & 0x1FFF_FFE0;
            let last = header >> 31 != 0;
            let plen = ((header & 0xFF) + 1) as u32;
            let op = (header >> 8) & 7;
            let bus = (header >> 16) & 3;
            if op == 0 {
                let frame = self.read32(addr.wrapping_add(8));
                let command = frame & 0xFF;
                let reci = (frame >> 8) & 0xFF;
                let sender = (frame >> 16) & 0xFF;
                let mut in_args = Vec::with_capacity(plen.saturating_sub(1) as usize);
                for i in 1..plen {
                    in_args.push(self.read32(addr.wrapping_add(8 + i * 4)));
                }
                let reply = if bus == 0 && (reci & 0x20) != 0 {
                    let (code, payload) = self.maple_reply(command, reci);
                    let reply_reci = if self.vmu.connected { reci | 0x01 } else { reci };
                    Some((code, reply_reci, payload))
                } else if bus == 0 && (reci & 0x01) != 0 && self.vmu.connected {
                    let (code, payload) = self.vmu.handle_maple(command, &in_args);
                    Some((code, reci, payload))
                } else {
                    None
                };
                if let Some((code, reply_reci, payload)) = reply {
                    self.maple_log.push(format!(
                        "bus={bus} cmd=0x{command:02x} reci=0x{reci:02x} len={plen} reply=0x{code:02x} {} byte",
                        payload.len()
                    ));
                    if dest != 0 {
                        let words = (payload.len() / 4) as u32;
                        self.write32(
                            dest,
                            (code as u32) | (sender << 8) | (reply_reci << 16) | (words << 24),
                        );
                        for (i, chunk) in payload.chunks(4).enumerate() {
                            let mut w = [0u8; 4];
                            w[..chunk.len()].copy_from_slice(chunk);
                            self.write32(dest.wrapping_add(4 + i as u32 * 4), u32::from_le_bytes(w));
                        }
                    }
                } else if dest != 0 {
                    self.write32(dest, 0xFFFF_FFFF);
                }
            }
            addr = addr.wrapping_add(if op == 0 { (2 + plen) * 4 } else { 4 });
            if last || addr < 0x0C00_0000 || addr > 0x0FFF_FFFF {
                break;
            }
        }
        self.regs.insert(0xA05F_6C18, 0);
        // SB_ISTNRM bit 12 = fine Maple DMA.
        self.raise_ist(1 << 12);
        self.maple_dma_count += 1;
    }

    /// Risposta del controller: stato del dispositivo (comando 1) o condizione
    /// attuale (comando 9). Formato dal protocollo Maple della console.
    fn maple_reply(&self, command: u32, _reci: u32) -> (u8, Vec<u8>) {
        const MFID_INPUT: u32 = 0x0100_0000;
        match command {
            1 | 2 => {
                let mut p = Vec::with_capacity(112);
                p.extend_from_slice(&MFID_INPUT.to_le_bytes());
                p.extend_from_slice(&0xFE06_0F00u32.to_le_bytes());
                p.extend_from_slice(&0u32.to_le_bytes());
                p.extend_from_slice(&0u32.to_le_bytes());
                p.push(0xFF); // area code
                p.push(0x00); // direction
                let mut name = [b' '; 30];
                let n = b"Dreamcast Controller";
                name[..n.len()].copy_from_slice(n);
                p.extend_from_slice(&name);
                let mut brand = [b' '; 60];
                let b = b"Produced By or Under License From SEGA ENTERPRISES,LTD.";
                let len = b.len().min(60);
                brand[..len].copy_from_slice(&b[..len]);
                p.extend_from_slice(&brand);
                p.extend_from_slice(&0x01AEu16.to_le_bytes());
                p.extend_from_slice(&0x01F4u16.to_le_bytes());
                (if command == 1 { 0x05 } else { 0x06 }, p)
            }
            9 => {
                let mut p = Vec::with_capacity(12);
                p.extend_from_slice(&MFID_INPUT.to_le_bytes());
                let buttons = if self.pad.connected { self.pad.buttons } else { 0 };
                // Dreamcast Maple buttons are active-low (0 = pressed, 1 = released).
                // 0xF901 masks unused bits; omitting bitwise NOT holds A+B+X+Y+START
                // and triggers the mandatory soft-reset combo.
                p.extend_from_slice(&((!buttons) | 0xF901).to_le_bytes());
                p.push(self.pad.right_trigger);
                p.push(self.pad.left_trigger);
                p.push(self.pad.joy_x);
                p.push(self.pad.joy_y);
                p.push(0x80);
                p.push(0x80);
                (0x08, p)
            }
            3 | 4 => (0x07, Vec::new()),
            _ => (0xFD, Vec::new()),
        }
    }

    /// Registra un accesso ai registri Holly, per capire come il gioco
    /// configura l'hardware.
    fn note_holly(&mut self, a: u32, write: bool, value: u32) {
        if write {
            self.stat_hw_writes += 1;
        } else {
            self.stat_hw_reads += 1;
        }
        let e = self.holly_stats.entry(a).or_insert((0, 0, false));
        e.0 += 1;
        e.1 = value;
        e.2 = write;
        if self.holly_log.len() < 200 {
            self.holly_log.push((a, write, value));
        }
    }

    fn note_access(&mut self, addr: u32, write: bool, value: u32) {
        let page = addr & 0xFFFF_F000;
        *self.unmapped.entry(page).or_insert(0) += 1;
        self.unmapped_total += 1;
        if self.unmapped_log.len() < 60 {
            self.unmapped_log.push((addr, write, value));
        }
        self.note_hw(addr, write, value);
    }

    /// Traccia compatta degli accessi hardware interessanti, con il PC che
    /// li ha fatti: serve a confrontare il boot con la console.
    fn note_hw(&mut self, addr: u32, write: bool, value: u32) {
        if !self.hw_trace {
            return;
        }
        let phys = addr & 0x1FFF_FFFF;
        let interesting = (0x005F_0000..=0x005F_FFFF).contains(&phys)
            || (0x1000_0000..=0x107F_FFFF).contains(&phys)
            || (0x0070_0000..=0x0070_FFFF).contains(&phys)
            || (0x0071_0000..=0x0071_FFFF).contains(&phys);
        if !interesting {
            return;
        }
        let key = (phys, write);
        let e = self.hw_stats.entry(key).or_insert((0, 0, 0));
        e.0 += 1;
        e.1 = value;
        e.2 = self.pc;
    }

    /// Le zone hardware note ma non ancora emulate.
    pub fn top_unmapped(&self, n: usize) -> Vec<(u32, u64)> {
        let mut v: Vec<(u32, u64)> = self.unmapped.iter().map(|(a, c)| (*a, *c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.truncate(n);
        v
    }

    /// Offset nella RAM principale, se l'indirizzo cade in una delle finestre
    /// dell'Area 3 (16 MB + 3 mirror su 64 MB, Flycast addrspace.cpp:453).
    #[inline(always)]
    fn ram_offset(a: u32) -> Option<usize> {
        let hi = a >> 26;
        if hi == 0x23 || hi == 0x2B || hi == 0x03 {
            Some((a & 0x00FF_FFFF) as usize)
        } else {
            None
        }
    }

    /// Returns true only for the side-effect-free `NOP; BRA PC; NOP` loop in RAM.
    #[inline(always)]
    pub fn idle_spin_loop_at(&self, pc: u32) -> bool {
        if pc & 1 != 0 {
            return false;
        }
        let Some(start) = Self::ram_offset(pc) else {
            return false;
        };
        if start + 6 > self.ram.len() || self.ram[start] != 0x09 || self.ram[start + 1] != 0x00 {
            return false;
        }
        self.ram[start + 2] == 0xFD
            && self.ram[start + 3] == 0xAF
            && self.ram[start + 4] == 0x09
            && self.ram[start + 5] == 0x00
    }

    #[inline]
    fn vram_offset(a: u32) -> Option<usize> {
        match a {
            // 64-bit interleaved native VRAM view (textures, CH2 DMA, direct access).
            0xA400_0000..=0xA47F_FFFF | 0x0400_0000..=0x047F_FFFF => {
                Some((a & 0x007F_FFFF) as usize)
            }
            // 32-bit de-interleaved VRAM view (framebuffer, ISP/background tags).
            0xA500_0000..=0xA57F_FFFF
            | 0xA600_0000..=0xA67F_FFFF
            | 0x0500_0000..=0x057F_FFFF => Some(vram32_offset(a)),
            _ => None,
        }
    }

    /// Area 0 physical address for P0 (0x00/0x01), P1 (0x80/0x81), and P2
    /// (0xA0/0xA1) windows only. P4 addresses such as Store Queues
    /// (0xE000_0000..=0xE3FF_FFFF) must never alias AICA/Area 0.
    #[inline]
    fn area0(a: u32) -> Option<u32> {
        match a >> 25 {
            0x00 | 0x40 | 0x50 => Some(a & 0x01FF_FFFF),
            _ => None,
        }
    }

    #[inline]
    fn aica_offset(a: u32) -> Option<usize> {
        match Self::area0(a)? {
            // Wave memory (Flycast, sb_mem.cpp: 0x00800000-0x00FFFFFF).
            0x0080_0000..=0x00FF_FFFF => Some((a & 0x001F_FFFF) as usize),
            _ => None,
        }
    }

    /// Finestra dei registri AICA (0x00700000-0x00707FFF), come in Flycast
    /// (core/hw/holly/sb_mem.cpp: "AICA- Sound Cntr. Reg.").
    #[inline]
    fn aica_reg_offset(a: u32) -> Option<usize> {
        match Self::area0(a)? {
            0x0070_0000..=0x0070_7FFF => Some((a & 0x7FFF) as usize),
            _ => None,
        }
    }

    /// Offset nella finestra dell'interfaccia G2 (0x005F7800-0x005F78FF),
    /// dove stanno i registri dei quattro canali DMA.
    #[inline]
    fn g2_offset(a: u32) -> Option<u32> {
        let phys = a & 0x1FFF_FFFF;
        crate::dc::g2::G2::contains(phys).then(|| phys - crate::dc::g2::BASE)
    }

    /// Lettura di un registro del G2. Il registro di avvio ha un trucco:
    /// con l'interrupt del DMA audio ancora in attesa restituisce 1 una
    /// volta sola (Flycast, Read_SB_ADST), cosi' un gioco che ripete lo
    /// stesso trasferimento non lo fa due volte.
    fn g2_read(&mut self, off: u32, size: u32) -> u32 {
        if size == 4 {
            if let Some((index, reg)) = crate::dc::g2::G2::split(off & !3) {
                if reg == crate::dc::g2::ST {
                    return self.g2.read_st(index, self.istnrm & (1 << (15 + index)) != 0);
                }
            }
        }
        self.g2.read(off, size)
    }

    /// Esegue il trasferimento richiesto dal registro di avvio e segnala la
    /// fine con l'interrupt del canale G2 (bit 15..=18 di SB_ISTNRM).
    fn g2_run(&mut self) {
        let Some(transfer) = self.g2.take_transfer() else {
            return;
        };
        self.g2_copy(transfer.src, transfer.dst, transfer.len);
        self.g2.complete(&transfer);
        self.raise_ist(1 << (15 + transfer.channel));
    }

    /// Copia un blocco fra le aree emulate (Flycast,
    /// WriteMemBlock_nommu_dma): sorgente e destinazione possono essere RAM
    /// di sistema, VRAM o wave memory dell'AICA.
    fn g2_copy(&mut self, src: u32, dst: u32, len: u32) {
        let region = |a: u32| -> Option<(u8, usize, usize)> {
            if let Some(o) = Self::ram_offset(a) {
                return Some((0, o, RAM_SIZE));
            }
            if let Some(o) = Self::aica_offset(a) {
                return Some((1, o, AICA_SIZE));
            }
            match a {
                0xA400_0000..=0xA47F_FFFF | 0x0400_0000..=0x047F_FFFF => {
                    Some((2, (a & 0x007F_FFFF) as usize, VRAM_SIZE))
                }
                _ => None,
            }
        };
        let mut done = 0u32;
        while done < len {
            let s = src.wrapping_add(done);
            let d = dst.wrapping_add(done);
            let remaining = (len - done) as usize;
            if let (Some((sr, so, ssz)), Some((dr, doff, dsz))) = (region(s), region(d)) {
                let chunk = remaining.min(ssz - so).min(dsz - doff);
                let Self { ram, aica, vram, .. } = self;
                match (sr, dr) {
                    (0, 0) => ram.copy_within(so..so + chunk, doff),
                    (1, 1) => aica.copy_within(so..so + chunk, doff),
                    (2, 2) => vram.copy_within(so..so + chunk, doff),
                    (0, 1) => aica[doff..doff + chunk].copy_from_slice(&ram[so..so + chunk]),
                    (1, 0) => ram[doff..doff + chunk].copy_from_slice(&aica[so..so + chunk]),
                    (0, 2) => vram[doff..doff + chunk].copy_from_slice(&ram[so..so + chunk]),
                    (2, 0) => ram[doff..doff + chunk].copy_from_slice(&vram[so..so + chunk]),
                    (1, 2) => vram[doff..doff + chunk].copy_from_slice(&aica[so..so + chunk]),
                    (2, 1) => aica[doff..doff + chunk].copy_from_slice(&vram[so..so + chunk]),
                    _ => unreachable!(),
                }
                if sr == 2 || dr == 2 {
                    self.mark_vram_range_dirty(if dr == 2 { doff } else { so }, chunk);
                }
                done += chunk as u32;
                continue;
            }
            let byte = self.g2_read_byte(s);
            self.g2_write_byte(d, byte);
            done += 1;
        }
    }

    /// Copies a byte block from the disc/BIOS path into guest RAM, with a
    /// per-byte fallback for other memory-mapped destinations.
    pub fn write_ram_block(&mut self, addr: u32, data: &[u8]) {
        let mut done = 0usize;
        while done < data.len() {
            let a = addr.wrapping_add(done as u32);
            if let Some(offset) = Self::ram_offset(a) {
                let chunk = (data.len() - done).min(RAM_SIZE - offset);
                self.ram[offset..offset + chunk].copy_from_slice(&data[done..done + chunk]);
                done += chunk;
                continue;
            }
            for (index, &byte) in data[done..].iter().enumerate() {
                self.write8(a.wrapping_add(index as u32), byte);
            }
            break;
        }
    }

    #[inline]
    fn g2_vram_offset(addr: u32) -> Option<usize> {
        Self::vram_offset(addr)
    }

    fn g2_read_byte(&self, addr: u32) -> u8 {
        if let Some(o) = Self::ram_offset(addr) {
            return self.ram[o];
        }
        if let Some(o) = Self::g2_vram_offset(addr) {
            return self.vram[o];
        }
        if let Some(o) = Self::aica_offset(addr) {
            return self.aica[o];
        }
        0
    }

    fn g2_write_byte(&mut self, addr: u32, byte: u8) {
        if let Some(o) = Self::ram_offset(addr) {
            self.ram[o] = byte;
            return;
        }
        if let Some(o) = Self::g2_vram_offset(addr) {
            self.vram[o] = byte;
            self.mark_vram_dirty(o);
            return;
        }
        if let Some(o) = Self::aica_offset(addr) {
            self.aica[o] = byte;
        }
    }

    /// Scrittura nei registri AICA: applica gli effetti (reset dell'ARM7,
    /// DMA interno, interrupt verso lo SH4).
    pub fn aica_write(&mut self, off: u32, size: u32, value: u32) {
        let events = self.aica_regs.write(off, size, value);
        if events & crate::dc::aica::EV_ARM_RESET != 0 {
            self.arm_reset_pending = true;
        }
        if events & crate::dc::aica::EV_ARM_HOLD != 0 {
            self.arm_hold_pending = true;
        }
        if events & crate::dc::aica::EV_DMA != 0 {
            self.aica_internal_dma();
        }
        self.sync_aica_irq();
    }

    /// Sync AICA's SH-4 interrupt line to Holly SB_ISTEXT bit 1 (holly_SPU_IRQ).
    /// Matches Flycast (`holly_intc.h`) and bwalsh321/dc-recomp (`machine.cpp:777`).
    fn sync_aica_irq(&mut self) {
        let active = self.aica_regs.sh4_irq();
        if active && (self.istext & (1 << 1)) == 0 {
            self.aica_irq_count += 1;
        }
        if active {
            self.istext |= 1 << 1;
        } else {
            self.istext &= !(1 << 1);
        }
        self.recalc_irq();
    }

    /// Un campione audio: i timer dell'AICA avanzano e gli interrupt si
    /// aggiornano.
    pub fn tick_aica_sample(&mut self) {
        let _events = self.aica_regs.tick_sample(&self.aica);
        self.sync_aica_irq();
    }

    /// DMA interno dell'AICA (Flycast, AicaInternalDMA): trasferisce fra
    /// registri e wave memory, oppure azzera l'area indicata.
    fn aica_internal_dma(&mut self) {
        use crate::dc::aica::{DMA_ADDR_HI, DMA_ADDR_LO, DMA_CTRL, DMA_REG};
        let ctrl = self.aica_regs.raw32(DMA_CTRL);
        let dexe = ctrl & 1 != 0;
        let ddir = ctrl & (1 << 15) != 0;
        let dlg = ((ctrl >> 2) & 0x1FFF) as usize;
        let reg = self.aica_regs.raw32(DMA_REG);
        let drga = (((reg >> 2) & 0x1FFF) as usize) << 2;
        let dgate = reg & (1 << 15) != 0;
        // DMEA_hi sta nei bit 18-24 della parola (Flycast, aica.h:
        // CommonData_struct, u32 DMEA_hi:7 alla parola +0x80).
        let hi = (self.aica_regs.raw32(DMA_ADDR_HI) >> 18) & 0x7F;
        let lo = (self.aica_regs.raw32(DMA_ADDR_LO) >> 2) & 0x3FFF;
        let waddr = ((((hi << 16) | (lo << 2)) & 0x001F_FFFF) as usize);
        let len = dlg.min(self.aica.len().saturating_sub(waddr) / 4);
        if !dexe {
            return;
        }
        if dgate {
            if ddir {
                self.aica[waddr..waddr + len * 4].fill(0);
            } else {
                for index in 0..len {
                    self.aica_regs.write((drga + index * 4) as u32, 4, 0);
                }
            }
        } else {
            for index in 0..len {
                let at = waddr + index * 4;
                let source = (drga + index * 4) as u32;
                if ddir {
                    let value = self.aica_regs.read(source, 4);
                    self.aica[at..at + 4].copy_from_slice(&value.to_le_bytes());
                } else {
                    let value = u32::from_le_bytes([
                        self.aica[at],
                        self.aica[at + 1],
                        self.aica[at + 2],
                        self.aica[at + 3],
                    ]);
                    self.aica_regs.write(source, 4, value);
                }
            }
        }
        let _events = self.aica_regs.dma_done();
        self.sync_aica_irq();
    }

    /// Indice nella wave memory: un accesso non puo' uscire dal vettore.
    #[inline(always)]
    fn aica_index(&self, addr: u32, size: usize) -> usize {
        let o = (addr & 0x001F_FFFF) as usize;
        if o + size > self.aica.len() {
            self.aica.len() - size
        } else {
            o
        }
    }

}
