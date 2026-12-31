# TODO

Live issue tracking is maintained in **Beads** (`bd`) under epic **`pietr-uuew`** (label `curvafaro`).
This file summarizes the current state and remaining milestones.

## Done
- [x] **Second audit fixes, graphics polish & release `0.2.13` (2026-12-31)**: cached bootstrap order and GUI Verify checkbox wiring, X11 focus key clear, Linux audio probe fallback, unique VMU backups and block-read bounds, bounded overlay blend, cross-region G2 DMA, pure-Rust installer SHA-256, curved CRT + cinematic highlight/vignette shaders, launcher upscaler sync/footer, and headless GUI checkbox test.
- [x] **Repository audit fixes & release `0.2.11` (2026-12-31)**: boot size/known-copy checks, `--verify-disc` exit status, checksum-verified portable Rust installer, protected/atomic VMU saves, reusable software overlay, disc geometry cache, bulk GD-ROM/DMA reads, bounded interpreter PC histogram, dead code removal and module splits (all source files <=600 lines); Windows GNU verbatim-path linker fix for issue #1.
- [x] **Advanced GPU filters & D3D11 pipeline (`0.2.5`–`0.2.9`, shipped)**: 16x anisotropic filtering, 2x/4x MSAA, FXAA, Lanczos3, CRT/scanlines, xBRZ, GPU YUV422 shader decode, VRAM dirty-page texture cache, camera motion vectors (`XMTRX` -> `R16G16_FLOAT`), 16:9 zoom/crop without stretch, and D3D11 state deduplication.
- [x] **Linux native X11 window & audio backend (`0.2.2`, 2026-12-30)**: zero-dep runtime `dlopen("libX11.so.6")` X11 window (`src/win_stub.rs`) with `WM_DELETE_WINDOW`, `_NET_WM_STATE_FULLSCREEN`, scaling, and keyboard→Maple/`F9` mapping, plus Linux `pacat`/`aplay` 44.1 kHz stereo audio (`src/audio.rs`) with adaptive stretch and wall-clock pacing.
- [x] **ARMv4T `STRH`/`LDRH`/scaled-register fixes + `0x8c02318c` discovery (`0.2.1`, 2026-12-30)**: fixed positive-offset halfword transfers routed to `multiply_long`, fixed `I` bit & 8-bit immediate offset in `halfword_transfer`, applied barrel shift in `load_store`, and added `sts.l pr,@-r15; mova` prologue discovery (`8,815` functions). Verified on strict native x86-64: `1.9B` FMV `audible=93,096`, `5.6B` `key_ons=32, audible=137,182, polys=3118, tris=17467, bad=0`.
- [x] **Host AICA audio mixer + Windows `waveOut` + `0x8c0a89ba` discovery (`0.2.0`, 2026-12-30)**: 64-channel PCM16/PCM8/ADPCM mixer (`src/dc/aica.rs`, Flycast-verified `DIPAN`), zero-dep WinMM `waveOut` streaming with adaptive stretch/pacing (`src/audio.rs`) wired to `F9` Master Volume & Mute, VBlank-only frame pacing (`src/game.rs`), and leaf SP-alloc prologue discovery (`0x8c0a89ba`).
- [x] **Championship / Single Race AOT completeness + 3D texture cache (`0.1.7`, 2026-12-30)**: 2-byte aligned prologue discovery (`0x8c0ad866`), `MOV #imm` switch bounds (`0x8c054e70`), attract-mode prologue `0x8c070804` (`8,721` functions), VRAM dirty-page GPU texture cache, and on-screen + `logs/last-stop.txt` AOT stop report.
- [x] **Default to `NATIVE x86-64` on direct launch (`0.1.6`, 2026-12-30)**: launching a compiled `segagt.exe` directly without `--native-window` now defaults to native x86-64 AOT (`37.8 FPS` measured over 6.59B instructions / 1,651 frames in D3D11 window) instead of falling back to the interpreter, with an explicit `NATIVE x86-64` title-bar indicator.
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

## Release Roadmap (synced with Beads epic `pietr-uuew`)

### `v0.1.7` — Live 3D Driving & Attract-Mode AOT Completeness (`pietr-uuew.11`)
- [x] Attract-mode / Championship targets `0x8c070804`, `0x8c054e70`, `0x8c0ad866` translated via general discovery fixes.
- [x] Manual race start and finish verified by the user on strict native x86-64 `segagt` (`0.1.7`).
- [x] Scripted Championship target `0x8c0a89ba` discovered via leaf SP-alloc prologue scan (`0.2.0`).
- [x] Scripted `MODE SELECT -> down -> A` target `0x8c02318c` discovered via `sts.l pr,@-r15; mova` (`0.2.1`, `8,815` functions, zero stops through `5.6B`).

### `v0.2.0`–`v0.2.1` — Host AICA Audio Output (`pietr-uuew.12`)
- [x] Mix AICA 64-channel PCM/ADPCM wave memory at 44.1 kHz stereo and stream to Windows `waveOut` with adaptive stretch/pacing (`src/dc/aica.rs`, `src/audio.rs`).
- [x] Wire live `F9` Master Volume and Mute controls to the host audio mixer.
- [x] Fixed ARMv4T `STRH`/`LDRH`/scaled-register bugs so Sega GT's ARM7 driver outputs live audible audio (`audible=93,096` at `1.9B` FMV, `key_ons=32, audible=137,182` at `5.6B`).
- [x] Added zero-dep Linux audio backend (`pacat`/`aplay`) alongside native X11 window (`0.2.2`).

### `v0.2.5` - Advanced GPU Video Filters & D3D11 Pipeline Optimizations (`pietr-uuew.13`)
- [x] Add 16x Anisotropic Filtering and 2x/4x MSAA to the Direct3D 11 3D PVR2 pass.
- [x] Add new GPU post-process filters to `F9` & launcher: **FXAA**, **Lanczos3**, **CRT / Scanlines**, and **xBRZ** alongside FSR/RCAS, NIS, Bicubic, Bilinear, Nearest, and DLSS Auto.
- [x] Move CRI Sofdec YUV422→RGBA conversion to a GPU pixel shader, add VRAM dirty-page tracking (skip CPU hashing of static textures), and add 16:9 crop without stretch.
- [ ] Optional remaining polish: swapchain `DXGI_SWAP_EFFECT_FLIP_DISCARD` with tearing and true 16:9 widescreen FOV.

### `v0.3.0` - Linux GPU Acceleration (OpenGL/GLX) & Multi-Platform QA (`pietr-uuew.14`)
- [x] Zero-dep Linux X11 window (`dlopen("libX11.so.6")`) and `pacat`/`aplay` audio (`0.2.2`).
- [x] Zero-dep Linux OpenGL 3.3 / GLX hardware renderer (`dlopen("libGL.so.1")`): PVR2 3D, YUV422 shader decode, texture cache, MSAA, all upscalers/FXAA/cinematic FX, overlay compositing and CPU fallback (`src/gpu/glx*.rs`, tested on Mesa llvmpipe under WSLg).
- [ ] Add Linux gamepad polling on x86-64.
- [ ] Complete clean-PC end-to-end RecompLauncher Easy Setup (`--install-rust`) QA on Windows and Linux.

### `v0.4.0` — Modding Architecture (`pietr-uuew.10`)
- [ ] Add GD-ROM VFS asset override layer (`mods/`), hash-based HD texture replacement in the GPU texture cache, and data-driven car/track/camera/60fps hooks.
- [ ] Add mod enable/load-order UI in `curvafaro-launcher`, `F9`, and RecompLauncher (`mods: true`).
