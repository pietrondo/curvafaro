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

## In Progress
- [ ] `pietr-uuew.5` — Native AOT verification (`--prepare` regeneration with `Op::Pref` + rebuild) and Maple input toward Title / Menu / Race.
- [ ] `pietr-c8e1` — Fix/investigate `0x8E5A_0000..=0x8E5B_FFFF` accesses between 1.2B (`MPEG Sofdec`, `unmapped=8,089`) and 2.0B (`PC 0x8C143B9C`, `unmapped=37,641`): uniform `1,046`–`1,700` hits across `0x8E5AA000`..`0x8E5BB000` (Area 3 RAM mirror missing in `Memory::ram_offset`, which only maps `0x0C`/`0x8C`/`0xAC`, or a guest heap pointer with `+0x0200_0000` offset). Verify against Flycast Area 3 mirror semantics (`0x0C..=0x0F`, `0x8C..=0x8F`, `0xAC..=0xAF` → `a & 0x00FF_FFFF`) and check the game screen past 2.0B.

## Next Milestones
- [ ] Reach and capture authentic Sega GT Title / `PRESS START` screen and advance into Main Menu with Maple `START`.
- [ ] Render and drive the first in-game 3D race frame; verify physics/HUD/controls against original behavior.
- [ ] Regenerate `src/gen/` via `--prepare` and verify native AOT `segagt` boot + performance.
- [ ] Hook up host audio output from AICA wave memory / DSP.
- [ ] Implement VMU save persistence under `RECOMPLAUNCHER_DATA`.
- [ ] Complete RecompLauncher clean-PC packaging checklist (Windows + Linux) and pass `--audit-release`.
