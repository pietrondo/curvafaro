#[cfg(test)]
mod tests {
    use super::*;
    use crate::dc::pvr2::display_frame;

    fn pack_pkt(words: [u32; 8]) -> [u8; 32] {
        let mut out = [0u8; 32];
        for (i, w) in words.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        out
    }

    fn setup_pvr_regs(mem: &mut Memory) {
        mem.write32(0xA05F_8020, 0x0040_0000); // PARAM_BASE
        mem.write32(0xA05F_8044, 0x0000_0005); // FB_R_CTRL: enable + RGB565
        mem.write32(0xA05F_8048, 0x0000_0009); // FB_W_CTRL: RGB565
        mem.write32(0xA05F_804C, 0x0000_00A0); // FB_W_LINESTRIDE: 640 * 2 bytes
        mem.write32(0xA05F_8050, 0x0020_0000); // FB_R_SOF1
        mem.write32(0xA05F_805C, 0x0017_7D3F); // FB_R_SIZE: 640x480 RGB565
        mem.write32(0xA05F_8060, 0x0020_0000); // FB_W_SOF1
        mem.write32(0xA05F_8068, 0x027F_0000); // FB_X_CLIP: 0..639
        mem.write32(0xA05F_806C, 0x01DF_0000); // FB_Y_CLIP: 0..479
        mem.write32(0xA05F_8088, 0x0000_0000); // ISP_BACKGND_D
    }

    #[test]
    fn renders_flat_opaque_triangle_into_fb_w_sof1() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);

        // Opaque polygon, packed color, flat shading, depth always (7 << 29).
        let packets = vec![
            pack_pkt([0x8080_0000, 0xE000_0000, 0x0000_0000, 0, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 10.0f32.to_bits(), 10.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xE000_0000, 100.0f32.to_bits(), 10.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xF000_0000, 10.0f32.to_bits(), 100.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0; 8]),
        ];
        let stats = render_frame(&mut mem, &packets);
        assert_eq!(stats.polys, 1);
        assert_eq!(stats.tris, 1);

        let frame = display_frame(&mem).expect("frame active");
        assert_eq!(frame.pixels[20 * 640 + 20], 0x00FF_0000);
        assert_eq!(frame.pixels[0], 0x0000_0000);
    }

    #[test]
    fn renders_textured_twiddled_rgb565_sprite() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);

        // Fill an 8x8 twiddled RGB565 texture at 64-bit VRAM offset 0x0010_0000 with pure green (0x07E0).
        let tex_base = 0x0010_0000usize;
        for i in 0..64 {
            let off = tex_base + i * 2;
            mem.vram[off..off + 2].copy_from_slice(&0x07E0u16.to_le_bytes());
        }
        // Sprite (para 5), textured (bit 3), opaque list 0, TSP decal (0), 8x8 (0), TCW RGB565 (1 << 27).
        let tcw = 0x0800_0000u32 | ((tex_base as u32) >> 3);
        let packets = vec![
            pack_pkt([0xA080_0008, 0xE000_0000, 0x0000_0000, tcw, 0xFFFF_FFFF, 0, 0, 0]),
            pack_pkt([
                0xF000_0000,
                16.0f32.to_bits(), 16.0f32.to_bits(), 1.0f32.to_bits(),
                48.0f32.to_bits(), 16.0f32.to_bits(), 1.0f32.to_bits(),
                48.0f32.to_bits(),
            ]),
            pack_pkt([
                48.0f32.to_bits(), 1.0f32.to_bits(),
                16.0f32.to_bits(), 48.0f32.to_bits(), 0,
                0x0000_0000, 0x3F80_0000, 0x3F80_3F80,
            ]),
            pack_pkt([0; 8]),
        ];
        let stats = render_frame(&mut mem, &packets);
        assert_eq!(stats.sprites, 1);
        assert_eq!(stats.tris, 2);
        assert_eq!(stats.textures, 1);

        let frame = display_frame(&mem).expect("frame active");
        let p = frame.pixels[32 * 640 + 32];
        assert_eq!(p, 0x0000_FC00); // RGB565 0x07E0 expanded in pvr2::pixel
    }

    #[test]
    fn decodes_vq_texture_and_blends_translucent_triangle() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);

        // VQ 8x8 RGB565 texture at 0x001000: codebook entry 0 is solid blue (0x001F).
        let base = 0x001000usize;
        for j in 0..4 {
            let off = base + j * 2;
            mem.vram[off..off + 2].copy_from_slice(&0x001Fu16.to_le_bytes());
        }
        let tex = decode_texture(&mem, 0, (1 << 30) | (1 << 27) | (base as u32 >> 3), 0, 0);
        assert_eq!((tex.w, tex.h), (8, 8));
        assert_eq!(tex.px[0], 0xFF00_00FF);

        // Opaque red triangle behind translucent 50% green triangle (src_alpha, inv_src_alpha).
        // TSP: src_blend=4 (src_alpha) << 29 | dst_blend=5 (inv_src_alpha) << 26 | use_alpha (1 << 20).
        let tsp_trans = (4 << 29) | (5 << 26) | (1 << 20);
        let packets = vec![
            pack_pkt([0x8080_0000, 0xE000_0000, 0, 0, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 0.0f32.to_bits(), 0.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xE000_0000, 64.0f32.to_bits(), 0.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xF000_0000, 0.0f32.to_bits(), 64.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0; 8]),
            pack_pkt([0x8280_0000, 0xE000_0000, tsp_trans, 0, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 0.0f32.to_bits(), 0.0f32.to_bits(), 0.8f32.to_bits(), 0, 0, 0x8000_FF00, 0]),
            pack_pkt([0xE000_0000, 64.0f32.to_bits(), 0.0f32.to_bits(), 0.8f32.to_bits(), 0, 0, 0x8000_FF00, 0]),
            pack_pkt([0xF000_0000, 0.0f32.to_bits(), 64.0f32.to_bits(), 0.8f32.to_bits(), 0, 0, 0x8000_FF00, 0]),
            pack_pkt([0; 8]),
        ];
        render_frame(&mut mem, &packets);
        let frame = display_frame(&mem).expect("frame active");
        let p = frame.pixels[10 * 640 + 10];
        let r = (p >> 16) & 0xFF;
        let g = (p >> 8) & 0xFF;
        assert!(r > 90 && r < 160, "expected blended red, got r={r} p={p:#x}");
        assert!(g > 90 && g < 160, "expected blended green, got g={g} p={p:#x}");
    }

    #[test]
    fn untextured_intensity_with_offset_bit_uses_32b_header() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);
        // vol=0, col=2, tex=0, off=1 (0x8000_0024): 32-byte Polygon Type 1 header.
        let one = 1.0f32.to_bits();
        let packets = vec![
            pack_pkt([0x8000_0024, 0xE000_0000, 0, 0, one, one, 0, 0]),
            pack_pkt([0xE000_0000, 0.0f32.to_bits(), 0.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, one, 0]),
            pack_pkt([0xE000_0000, 64.0f32.to_bits(), 0.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, one, 0]),
            pack_pkt([0xF000_0000, 0.0f32.to_bits(), 64.0f32.to_bits(), 0.5f32.to_bits(), 0, 0, one, 0]),
            pack_pkt([0; 8]),
        ];
        let stats = render_frame(&mut mem, &packets);
        assert_eq!(stats.polys, 1);
        assert_eq!(stats.tris, 1);
        assert_eq!(stats.bad_params, 0);
    }

    #[test]
    fn extract_scene_builds_gpu_vertices_and_batches_matching_stats() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);
        let packets = vec![
            pack_pkt([0x8080_0000, 0xE000_0000, 0x0000_0000, 0, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 10.0f32.to_bits(), 10.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xE000_0000, 90.0f32.to_bits(), 10.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0xF000_0000, 10.0f32.to_bits(), 90.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_0000, 0]),
            pack_pkt([0; 8]),
        ];
        let scene = extract_scene(&mut mem, &packets, 42);
        assert_eq!(scene.scene_id, 42);
        assert_eq!(scene.width, 640);
        assert_eq!(scene.height, 480);
        assert_eq!(scene.stats.polys, 1);
        assert_eq!(scene.stats.tris, 1);
        assert_eq!(scene.batches.len(), 1);
        assert_eq!(scene.batches[0].start, 0);
        assert_eq!(scene.batches[0].count, 3);
        assert_eq!(scene.vertices.len(), 3);
        assert!((scene.vertices[0].base[0] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn extract_scene_reuses_decoded_texture_until_vram_page_is_written() {
        let mut mem = Memory::new();
        setup_pvr_regs(&mut mem);
        // Linear non-twiddled RGB565 8x8 texture at VRAM offset 0x000000.
        let tcw = (1 << 27) | (1 << 26); // fmt=1 (RGB565), scan-order
        let tsp = 0u32; // 8x8
        mem.write16(0xA400_0000, 0xF800); // pure red pixel
        let packets = vec![
            pack_pkt([0x8080_0008, 0xE000_0000, tsp, tcw, 0, 0, 0, 0]),
            pack_pkt([0xE000_0000, 0.0f32.to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_FFFF, 0]),
            pack_pkt([0xE000_0000, 64.0f32.to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_FFFF, 0]),
            pack_pkt([0xF000_0000, 0.0f32.to_bits(), 64.0f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0xFFFF_FFFF, 0]),
            pack_pkt([0; 8]),
        ];
        let s1 = extract_scene(&mut mem, &packets, 1);
        let s2 = extract_scene(&mut mem, &packets, 2);
        let (&k, t1) = s1.textures.iter().next().unwrap();
        let t2 = s2.textures.get(&k).unwrap();
        assert!(std::sync::Arc::ptr_eq(t1, t2), "unchanged VRAM must reuse cached Arc<GpuTexture>");
        assert!(t1.rgba[0] > 240 && t1.rgba[2] < 15);

        // Overwrite pixel 0 with pure blue; cache must invalidate and re-decode.
        mem.write16(0xA400_0000, 0x001F);
        let s3 = extract_scene(&mut mem, &packets, 3);
        let t3 = s3.textures.get(&k).unwrap();
        assert!(!std::sync::Arc::ptr_eq(t1, t3), "VRAM write must invalidate cached Arc<GpuTexture>");
        assert!(t3.rgba[0] < 15 && t3.rgba[2] > 240, "expected updated blue pixel, got {:?}", &t3.rgba[..4]);
    }
}
