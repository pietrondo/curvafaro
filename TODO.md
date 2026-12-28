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
- [x] Reached authentic **Sega GT Main Menu (`MODE SELECT`)** via live Maple input (`START` at 1.70B skips intro FMV → 2.23B skips title intro → 2.35B opens `NEW GAME / CONTINUE` (`target/mainmenu-2700.png`, `render=399, polys=47, tris=90, bad=0`) → 2.50B selects `NEW GAME` and enters **`MODE SELECT`** (`Championship`, `Single race`, `Time attack`, `Dual race`, `Replay booth`, `Memory card`, `Internet`, `Options` — `target/newgame-3200.png`, `render=462, polys=184, tris=366, TA dma=1255, bad=0`)).
- [x] Added Rust desktop launcher GUI (`crates/curvafaro-launcher`, `eframe 0.31`) + schema-validated `recomplauncher.json` (`start.opens = "game"`, TOML config/settings, saves/logs folders, actions).

## In Progress
- [ ] `pietr-uuew.5` — Native AOT verification (`StsPr`/`StsMach`/`StcGbr`/`Lds*`/`Ldc*` emitted + `0x8c16ac02` added in `75c4e7f`; regenerate via `--prepare` + rebuild `segagt`) and Maple navigation from **`MODE SELECT`** into **Single Race / Time Attack** and the first 3D race frame.

## Next Milestones
- [x] Reach and capture authentic Sega GT Title / `PRESS START BUTTON` (`target/menu-3000.png`), `NEW GAME / CONTINUE` (`target/mainmenu-2700.png`), and **`MODE SELECT` Main Menu** (`target/newgame-3200.png`).
- [ ] Navigate `MODE SELECT` → `Single race` / `Time attack` → car/track select → render and drive the first in-game 3D race frame; verify physics/HUD/controls against original behavior.
- [ ] Regenerate `src/gen/` via `--prepare` and verify full native AOT `segagt` boot + performance through `MODE SELECT` and race.
- [ ] Hook up host audio output from AICA wave memory / DSP (and fix remaining ARM7 instruction gaps).
- [ ] Implement VMU save persistence under `RECOMPLAUNCHER_DATA`.
- [ ] Complete RecompLauncher clean-PC packaging checklist (Windows + Linux) and pass `--audit-release`.
