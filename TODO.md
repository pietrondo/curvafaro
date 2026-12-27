# TODO

Live issue tracking is maintained in **Beads** (`bd`) under epic **`pietr-uuew`** (label `curvafaro`).
This file summarizes the current state and remaining milestones.

## Done
- [x] `pietr-uuew.1` — G2 DMA interface (`RAM ↔ AICA/VRAM`) with per-channel Holly IRQs (`26a849f`).
- [x] `pietr-uuew.2` — `STARTRENDER` raises Holly `RENDER_DONE` IRQ bits 0/1/2 (`9cad822`).
- [x] `pietr-uuew.4` — GD-ROM `0x28` (`GET_VERSION`), `0x10` (`PIOREAD`), and `status[2]` byte count (`6d44208`).
- [x] `pietr-cr7u` — Raise `MAX_READ_SECTORS` to 8192 for full Sega GT loads (`3cbf348`).
- [x] `pietr-d7ur` — 5-partition EU PAL FlashROM layout + return `0` on read success (`3cbf348`).
- [x] `pietr-uuew.6` — CH2 DMA texture/VRAM upload path (`0x1100_0000`) (`dba9f89`).
- [x] `pietr-invp` — AICA RTC (`0x0071_0000`) and SH-4 OC address array (`0xF400_0000`) (`dba9f89`).
- [x] `pietr-uuew.7` — Maple active-low buttons fix + `0xA400_0000` 64-bit VRAM window (`dba9f89`).
- [x] `pietr-uuew.3` — `area0()` fix, SH-4 Store Queues (`QACR0`/`QACR1` + `PREF`), `FMOV.D`/`XD` fix, 32/64-bit VRAM interleaving, double-buffered TA framing, and PVR2 TA software rasterizer (`5051c1a`). First authentic 640×480 frames rendered: `Presented by SEGA®` and `MPEG Sofdec Copyright © 1998 CRI`.
- [x] Interactive Win32 window (`WS_OVERLAPPEDWINDOW` + `GetClientRect`), keyboard→Maple controller mapping (`diag --window`, `segagt`), `--start-after` (`2f29cb3`).
- [x] Local disk cleanup: `8605.4 MB → 271.1 MB` (−8.14 GB).
- [x] `pietr-c8e1` — Dreamcast Area 3 RAM mirroring (`0x0C..=0x0F`, `0x8C..=0x8F`, `0xAC..=0xAF` → `& 0x00FF_FFFF`, Flycast `addrspace.cpp:453`): dropped 2.0B `unmapped` from `37,641 → 16,131` (−21,510).
- [x] `pietr-sg93` — Fixed ARM7 FIQ `LDMIA sp!, {pc}^` writeback clobbering `SP_svc` and restricted FIQ banking to `r8..r14` (`8a83653`). Unblocked the 2.0B–2.8B post-splash sound queue stall (`f_8c036814`) and rendered the authentic 640×480 **Sega GT** Title Screen (`polys=56, tris=108, textures=12, bad=0`).
- [x] GD-ROM `GDCC_GETTOC2` (`0x13`) + NRG v1/v2 (`DAOI` + `ETNF`) TOC parser (`8ee3f70`): eliminated the 1.71M retry storm (`cmds[19]` `1,710,987 → 1`), halved 3.0B runtime, and reached the pulsing **`PRESS START BUTTON`** Title Screen (`target/menu-3000.png`).

## In Progress
- [ ] `pietr-uuew.5` — Native AOT verification (`boot-test` compiled `target/boot-test/segagt.exe`, reached 33.3M native instructions up to uncompiled entry `0x8c16ac02`) and Maple input from Title Screen (`PRESS START BUTTON`) into Main Menu and Race.
- [ ] RecompLauncher SDK compliance & Rust desktop launcher GUI (`crates/curvafaro-launcher`, `recomplauncher.json` with `opens: "game"`, settings, saves/logs folders, and actions).

## Next Milestones
- [x] Reach and capture authentic Sega GT Title / `PRESS START BUTTON` screen (`target/menu-3000.png`, `target/menu-3300.png`).
- [ ] Advance past `PRESS START BUTTON` into Main Menu with Maple input and capture Main Menu frame.
- [ ] Render and drive the first in-game 3D race frame; verify physics/HUD/controls against original behavior.
- [ ] Add missing AOT entries (`0x8c16ac02`, `StsPr`/`StsMach`/`StcGbr` in `sh4/emit.rs`), regenerate `src/gen/` via `--prepare`, and verify full native AOT `segagt` boot + performance.
- [ ] Hook up host audio output from AICA wave memory / DSP (and fix remaining ARM7 instruction gaps).
- [ ] Implement VMU save persistence under `RECOMPLAUNCHER_DATA`.
- [ ] Complete RecompLauncher clean-PC packaging checklist (Windows + Linux) and pass `--audit-release`.
