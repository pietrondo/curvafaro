# TODO

Live issue tracking is maintained in **Beads** (`bd`) under epic **`pietr-uuew`** (label `curvafaro`).
This file summarizes the current state and remaining milestones.

## Done
- [x] **Native x86-64 AOT 6.2x speedup + CRI Sofdec `SWAP.B` & D3D11 VRAM texture refresh fixes (`0.1.5`, 2026-12-30)**: fixed SH-4 `SWAP.B` upper-16-bit preservation (fixing CRI Sofdec MPEG-1 bitstream refill corruption), added live `UpdateSubresource` D3D11 GPU texture refresh, removed debug overlay flash during blank scene transitions, and sped up native AOT `1.5B` boot from `51s–59s` → **`8.88s`** (~169M SH-4 steps/sec) via intra-function AOT loops, block-level step/video coalescing, inlined RAM/AICA bus paths, direct `p1_table()` dispatch, batched ARM7 stepping, and `-O3` runtime crates.
- [x] **32-crate parallel local AOT build & zero-prerequisite portable Rust installer (`0.1.3`–`0.1.4`, 2026-12-29)**: decoupled `segagt-core` + 32 parallel `part_000..part_031` crates (`19m 33s → 2m 19s` cold, `<5s` warm runtime rebuilds) and automatic portable `x86_64-pc-windows-gnu` / Linux rustup installer (`--install-rust`).
- [x] `pietr-uuew.5` — **Strict Native x86-64 AOT (`segagt --native`) verified to 3D Race Track (`0.1.2`, 2026-12-29)**: added VMU completion callback `0x8c054598` (`6,914` functions in `325` modules, `0` unemitted opcodes) and verified strict native x86-64 continuously through **`10,500,000,109` guest instructions (`2,120,433,464` native blocks, zero interpreter fallback, `bad=0`)** across Title Screen (`2.2B`), `MODE SELECT` with VMU (`3.2B`), 3D `PEUGEOT 206 XS` (`5.6B`, `tris=2133`), and 3D `DEEP ROCK ROAD` Race Track (`10.5B`, `polys=1311, tris=7158, textures=71, bad=0`). Removed interpreter preview selector from launcher GUI & `recomplauncher.json`.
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

- [x] **First authentic 3D Car Preview & 3D Race Track rendered (`diag` interpreter + software PVR2 TA rasterizer, 2026-12-29)**: fixed SH-4 FPU `0x__FD` decode collision (`FTRV`, `FSCHG`, `FRCHG`, `FPCHG` were swallowed by `Op::Fsca`), implemented `FRCHG`/`FSCHG`/`FPCHG`, fixed `FIPR` (`nn`/`mm` vector indices) and `FTRV` (`n & 0xC` + alternate bank `XMTRX`), emitted all 5 in AOT `emit.rs`, and fixed PVR2 TA 32B/64B polygon header framing + empty-EOL Store Queue residue handling (matching Flycast `ta.cpp`). Verified via scripted `--press`/`--snap`: 3D `PEUGEOT 206 XS` (`5.6B`, `tris=2207, bad=0`), 3D `DEEP ROCK ROAD` diorama (`6.1B–9.2B`, `tris=2251, bad=0`), and **3D `DEEP ROCK ROAD` in-race track** (`9.5B–10.5B`, `render=1268, polys=1311, tris=7023, textures=71, bad=0`, `GDROM reads=111 sectors=9135`).

## In Progress
- [ ] Verify live driving controls/HUD/physics past the race intro camera on `DEEP ROCK ROAD` in strict native x86-64 `segagt --native-window`.

## Next Milestones
- [x] Reach and capture authentic Sega GT Title / `PRESS START BUTTON` (`target/menu-3000.png`), `NEW GAME / CONTINUE` (`target/mainmenu-2700.png`), **`MODE SELECT` Main Menu** (`target/newgame-3200.png`), **3D `PEUGEOT 206 XS`**, and **3D `DEEP ROCK ROAD` Race Track** (`target/race5-9500m.png`, `target/race5-10000m.png`).
- [ ] Verify active driving/HUD/physics past the race intro camera on `DEEP ROCK ROAD`.
- [x] `pietr-uuew.9` — **GPU 3D Hardware Renderer (zero-dependency Direct3D 11 for NVIDIA/AMD/Intel) & Upscaling (`0.1.1`, 2026-12-29)**: structured `TaScene` extraction on `STARTRENDER` bypassing CPU rasterization (`gpu_scene_only`), hardware 3D PVR2 HLSL pipeline (`1x`–`4K` internal resolution, `1/w` depth, VRAM→GPU texture cache, TSP blending, UserTileClip), GPU upscalers (**FSR/RCAS**, **NIS Sharpen**, **Bicubic**, **Bilinear**, **Nearest**, plus dynamic `sl.interposer.dll` NVIDIA DLSS probe with automatic FSR/RCAS fallback), and swapchain ARGB overlay composition.
- [x] `pietr-uuew.8` — **Interactive `F9` In-game Settings Overlay, Borderless Fullscreen, XInput & Launcher Configurator (`0.1.1`, 2026-12-29)**: 4-tab `F9` menu (`GRAPHICS`, `AUDIO`, `CONTROLS`, `GENERAL`) wired in both `segagt --native-window` and `diag --window`, live GPU/DLSS/VMU/FPS HUD, dynamic `xinput1_4.dll` gamepad support with deadzone, persistent `{data}/game-settings.toml`, synced with `curvafaro-launcher` and `recomplauncher.json`.
- [ ] Regenerate `src/gen/` via `--prepare` and verify full native x86-64 AOT `segagt` boot + performance through `MODE SELECT` and race.
- [ ] Hook up host audio output from AICA wave memory / DSP (and fix remaining ARM7 instruction gaps).
- [x] **Persistent 128 KB Dreamcast VMU saves (`src/dc/vmu.rs`, 2026-12-29)**: Maple Port A slot 1 VMU (`vmu_a1.bin` under `RECOMPLAUNCHER_DATA/saves/`) with formatted 200-free-block FAT and atomic save persistence.
- [x] **Dual-disc `.nrg` + `.cdi` (`Sega GT (Europe)[DCP].cdi`) & RecompLauncher `0.1.0` CI/Release (2026-12-29)**: dynamic ISO9660 geometry + DiscJuggler CDI TOC parser, dual verified hashes in launcher UI & `recomplauncher.json`, copyable Activity log, and GitHub Actions Windows x64 + Linux x86-64 release workflow.
- [ ] Complete RecompLauncher clean-PC packaging verification on Windows + Linux.
