#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_cache_line_parses_round_trip() {
        let key = "C:/games/Sega GT.cdi|798970711|12345";
        let line = format!("{key}\t2336\t455754104\t205023");
        let (parsed_key, geometry) = parse_geometry_line(&line).unwrap();
        assert_eq!(parsed_key, key);
        assert_eq!(geometry, (2336, 455_754_104, 205_023));
        assert!(parse_geometry_line("broken\tline").is_none());
    }

    #[test]
    fn parse_nrg_toc_extracts_daoi_audio_tracks_and_etnf_data_track() {
        // Minimal synthetic NRG v1 footer containing 2 DAOI audio tracks + 1 ETNF data track.
        let mut img = vec![0u8; 64];
        let footer_off = img.len() as u32;

        // DAOI chunk: 22-byte header + 2 * 30-byte track descriptors = 82 bytes.
        img.extend_from_slice(b"DAOI");
        img.extend_from_slice(&82u32.to_be_bytes());
        let mut hdr = [0u8; 22];
        hdr[20] = 1; // first track
        hdr[21] = 2; // last track
        img.extend_from_slice(&hdr);
        // Track 1: audio, sector_size=2352 (BE at +12..14), mode=0x07 (+14), start=150*2352, end=1000*2352.
        let mut t1 = [0u8; 30];
        t1[12..14].copy_from_slice(&2352u16.to_be_bytes());
        t1[14] = 0x07;
        t1[22..26].copy_from_slice(&(150u32 * 2352).to_be_bytes());
        t1[26..30].copy_from_slice(&(1000u32 * 2352).to_be_bytes());
        img.extend_from_slice(&t1);
        // Track 2: audio, start=1000*2352, end=2000*2352.
        let mut t2 = [0u8; 30];
        t2[12..14].copy_from_slice(&2352u16.to_be_bytes());
        t2[14] = 0x07;
        t2[22..26].copy_from_slice(&(1000u32 * 2352).to_be_bytes());
        t2[26..30].copy_from_slice(&(2000u32 * 2352).to_be_bytes());
        img.extend_from_slice(&t2);

        // ETNF chunk: 1 data track at LBA 13250, 100 sectors of 2336 bytes.
        img.extend_from_slice(b"ETNF");
        img.extend_from_slice(&20u32.to_be_bytes());
        img.extend_from_slice(&0u32.to_be_bytes()); // file offset
        img.extend_from_slice(&(100u32 * 2336).to_be_bytes()); // length
        img.extend_from_slice(&3u32.to_be_bytes()); // mode 2 form 1
        img.extend_from_slice(&13250u32.to_be_bytes()); // lba
        img.extend_from_slice(&0u32.to_be_bytes());

        img.extend_from_slice(b"END!");
        img.extend_from_slice(&0u32.to_be_bytes());
        img.extend_from_slice(b"NERO");
        img.extend_from_slice(&footer_off.to_be_bytes());

        let path = std::env::temp_dir().join(format!("segagt-toc-{}.nrg", std::process::id()));
        std::fs::write(&path, &img).unwrap();
        let mut disc = Disc::open(path.to_str().unwrap()).unwrap();
        let toc = disc.toc();
        let _ = std::fs::remove_file(&path);

        assert_eq!(toc.tracks.len(), 3);
        assert_eq!(
            (
                toc.tracks[0].number,
                toc.tracks[0].ctrl,
                toc.tracks[0].start_fad
            ),
            (1, 0, 150)
        );
        assert_eq!(
            (
                toc.tracks[1].number,
                toc.tracks[1].ctrl,
                toc.tracks[1].start_fad
            ),
            (2, 0, 1000)
        );
        assert_eq!(
            (
                toc.tracks[2].number,
                toc.tracks[2].ctrl,
                toc.tracks[2].start_fad
            ),
            (3, 4, 13400)
        );
        assert_eq!(toc.leadout_fad, 13500);
    }

    #[test]
    fn open_detects_cdi_style_2336_sector_iso_geometry_at_arbitrary_lba() {
        // Synthetic 2336-byte/sector image with PVD at LBA 183210, terminator at 183211,
        // root dir at 183212, and a small 1ST_READ.BIN at 183213.
        const SEC: usize = 2336;
        const PVD_LBA: u32 = 183_210;
        const ROOT_LBA: u32 = 183_212;
        const FILE_LBA: u32 = 183_213;
        let lead_pad = 128usize;
        let mut img = vec![0u8; lead_pad + 4 * SEC];

        // Sector 0: PVD (8-byte subheader + 2048-byte user data)
        let pvd = &mut img[lead_pad + 8..lead_pad + 8 + 2048];
        pvd[0] = 1;
        pvd[1..6].copy_from_slice(b"CD001");
        pvd[6] = 1;
        pvd[156 + 2..156 + 6].copy_from_slice(&ROOT_LBA.to_le_bytes());
        pvd[156 + 10..156 + 14].copy_from_slice(&2048u32.to_le_bytes());

        // Sector 1: Volume Descriptor Set Terminator
        let term = &mut img[lead_pad + SEC + 8..lead_pad + SEC + 8 + 2048];
        term[0] = 0xFF;
        term[1..6].copy_from_slice(b"CD001");
        term[6] = 1;

        // Sector 2: Root directory ("." entry + "1ST_READ.BIN;1")
        let root = &mut img[lead_pad + 2 * SEC + 8..lead_pad + 2 * SEC + 8 + 2048];
        root[0] = 34;
        root[2..6].copy_from_slice(&ROOT_LBA.to_le_bytes());
        root[10..14].copy_from_slice(&2048u32.to_le_bytes());
        root[25] = 2;
        root[32] = 1;
        root[33] = 0;
        let name = b"1ST_READ.BIN;1";
        let rec_len = 34 + name.len();
        root[34] = rec_len as u8;
        root[34 + 2..34 + 6].copy_from_slice(&FILE_LBA.to_le_bytes());
        root[34 + 10..34 + 14].copy_from_slice(&8u32.to_le_bytes());
        root[34 + 32] = name.len() as u8;
        root[34 + 33..34 + 33 + name.len()].copy_from_slice(name);

        // Sector 3: file payload
        let file = &mut img[lead_pad + 3 * SEC + 8..lead_pad + 3 * SEC + 8 + 8];
        file.copy_from_slice(b"SEGAGTOK");

        let path = std::env::temp_dir().join(format!("segagt-cdi-{}.cdi", std::process::id()));
        std::fs::write(&path, &img).unwrap();
        let mut disc = Disc::open(path.to_str().unwrap()).unwrap();
        assert_eq!(disc.sector_size, SEC as u64);
        assert_eq!(disc.base_lba, PVD_LBA);
        let entries = disc.list().unwrap();
        let found = disc.find(&entries, "1ST_READ.BIN").expect("1ST_READ.BIN found");
        assert_eq!(found.lba, FILE_LBA);
        assert_eq!(disc.read_at(found.lba, found.size as usize).unwrap(), b"SEGAGTOK");
        let _ = std::fs::remove_file(&path);
    }
}
