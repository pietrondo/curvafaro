# Changelog

All notable changes to Curvafaro are documented in this file.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [0.0.1] - 2026-12-28

First public development preview of Curvafaro (not yet playable to a 3D race).

### Added (2026-12-28)
- **Authentic Sega GT Main Menu (`MODE SELECT`) reached via live Maple input**:
  - Full verified boot chain in `diag`: `Presented by SEGA®` → `MPEG Sofdec Copyright © 1998 CRI` → `Sega GT — PRESS START BUTTON` → `NEW GAME / CONTINUE` → **`MODE SELECT`** (`Championship`, `Single race`, `Time attack`, `Dual race`, `Replay booth`, `Memory card`, `Internet`, `Options`, 640×480, `render=462`, `polys=184`, `tris=366`, `TA dma=1255`, `bad=0`).
- **Rust desktop launcher GUI & RecompLauncher SDK support** (`f6dffae`, `c7a9561`):
  - Standalone `crates/curvafaro-launcher` (`eframe 0.31`) with `.nrg` disc selector, Play / Verify / Translate & Build actions, English/Italian UI, resolution & backend settings, live log pane, and headless `prepare`/`play`/`verify` CLI bridge.
  - Upgraded `recomplauncher.json` (`start.opens = "game"`, TOML `config`/`settings`, `folders`, `saves`, `actions`, `exit_codes`, `mods: false`, `system`) validated against the official `recomplauncher.schema.json`.
  - Updated `RELEASE-ALLOWLIST.txt`, `tools/check-recomplauncher.py`, `tools/package-recomplauncher.ps1`, and `tools/audit-archive.ps1`.
- **GD-ROM `GDCC_GETTOC2` (`0x13`) & NRG v1/v2 (`DAOI`/`ETNF`) TOC parser** (`8ee3f70`):
  - Eliminated the 1.71M `GETTOC2` retry loop (`cmds[19]` `1,710,987 → 1`) and halved 3.0B runtime.
- **AOT SH-4 coverage** (`75c4e7f`):
  - Emitted `StsPr`, `StsMach`, `StcGbr`, `LdsPr`, `LdsMach`, `LdsMacl`, `LdcGbr`, and `LdcVbr` in `src/sh4/emit.rs` and added `0x8c16ac02` to `functions.extra`.

### Fixed (2026-12-28)
- **ARM7 FIQ LDM writeback & banking** (`8a83653`, `pietr-sg93`):
  - Preserved `SP_svc` across `LDMIA sp!, {pc}^` and restricted FIQ banking to `r8..r14`, unblocking the post-splash sound queue stall (`f_8c036814`) and unlocking the Sega GT Title Screen.

### Added (2026-12-27)
- **Interactive Win32 window & Maple keyboard input** (`2f29cb3`):
  - Bordered resizable Win32 window (`WS_OVERLAPPEDWINDOW` + `GetClientRect`) when running interactively (`background = false`).
  - Shared Windows keyboard-to-Dreamcast Maple controller mapping (`poll_pad_from_keyboard`) wired into `diag --window` and `segagt`.
  - `--start-after <N>` pulse flag and render/SQ counters in `diag`.
- **PVR2 TA parser & software rasterizer** (`5051c1a`):
  - New `src/dc/pvr2_ta.rs` (derived from `bwalsh321/dc-recomp` and `sp00nznet/dcrecomp`, GPL-2.0): parses 32/64-byte polygon/sprite/strip headers, decodes twiddled, stride, VQ, YUV422 and paletted textures, applies perspective-correct interpolation, depth compare (`1/w`), alpha test and translucent blending, and renders into `FB_W_SOF1`.
  - Dreamcast 32-bit ↔ 64-bit VRAM interleaving (`vram32_offset`) separating texture space (`0xA4xx_xxxx`) from framebuffer space (`0xA5xx_xxxx` / `0xA6xx_xxxx`).
  - SH-4 Store Queues (`0xE000_0000..=0xE3FF_FFFF`), `QACR0`/`QACR1` (`0xFF00_0038`/`0xFF00_003C`), and `Op::Pref` burst flushes to RAM, TA FIFO, and VRAM (`cpu.rs`, `emit.rs`, `mem.rs`).
  - Double-buffered TA streams keyed by `TA_ISP_BASE` / `PARAM_BASE` across `TA_LIST_INIT` and `STARTRENDER`.
  - Verified first authentic 640×480 frames: `Presented by SEGA®` (350M–700M) and `MPEG Sofdec Copyright © 1998 CRI` (1.2B), exiting splash loop into main game code at 2.0B.
- **CH2 VRAM texture DMA, AICA RTC, OC address array** (`dba9f89`):
  - Channel-2 DMA texture/VRAM upload path (`0x1100_0000..=0x117F_FFFF`) with Holly IRQ bit 19.
  - Mapped 64-bit VRAM window (`0xA400_0000..=0xA47F_FFFF`), AICA RTC (`0x0071_0000..=0x0071_000F` with write-enable), and SH-4 OC address array (`0xF400_0000..=0xF400_3FFF`).
- **GD-ROM `0x28` GET_VERSION, `0x10` PIOREAD, and `status[2]` byte count** (`6d44208`).
- **`STARTRENDER` → Holly `RENDER_DONE` IRQ bits 0/1/2** (`9cad822`).
- **G2 DMA interface** (`26a849f`): RAM↔AICA/VRAM transfers with per-channel Holly IRQ bits (`15 + channel`).

### Fixed (2026-12-27)
- Area 3 RAM mirroring (`0x0C..=0x0F`, `0x8C..=0x8F`, `0xAC..=0xAF` → `& 0x00FF_FFFF`, matching Flycast `core/hw/mem/addrspace.cpp:453`) in `src/dc/mem.rs` and `src/game.rs` (`pietr-c8e1`): eliminated `21,510` unmapped accesses at 2.0B (`37,641 → 16,131`).
- `area0()` routing hijack in `src/dc/mem.rs` (`5051c1a`): restricted to P0/P1/P2 Area 0 so P4 Store Queue writes no longer dump Kamui TA buffers into AICA wave memory.
- Interpreter `FMOV.D` and `aot_fmov_reg` wide/alternate `XD` bank handling in `src/dc/fpu.rs` (`5051c1a`).
- Maple button polarity in `src/dc/mem.rs` (`dba9f89`): fixed active-low encoding (`(!buttons) | 0xF901`), eliminating the forced `A+B+X+Y+START` soft-reset at 176.7M instructions.
- GD-ROM sector read truncation (`3cbf348`): raised `MAX_READ_SECTORS` from 256 to 8192 so Sega GT's 678-sector read (`id=6`) completes intact.
- FlashROM HLE (`3cbf348`): 5-partition EU PAL layout returning `0` on read success (`-1` out of bounds).
- G2 `g2_offset` eager underflow and `G2::write` trigger order (`26a849f`); removed 2 MB AICA wave-memory stdout flood from `hw_stats`.
- Guarded `native_dispatch_miss_does_not_execute_guest_nop` under `--bin diag` (`26a849f`).

### Added (2026-12-26)
- ARM7TDMI interpreter, AICA register bank, timers, FIQ CPSR/bank restoration, and handshake (`fa7c9da`, `63e57e8`).
- Diagnostic ARM7 PC histogram and expanded GPL-2.0 attribution in `CREDITS.md` (`d855dd2`, `000238c`).

### Changed (2026-12-26)
- Relicensed repository from MIT to GPL-2.0-or-later (`10454ca`) to allow reusing GPL-2.0 hardware runtime references (`flycast`, `dc-recomp`, `dream-recomp`, `dcrecomp`) with attribution.
