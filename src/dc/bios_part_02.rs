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
