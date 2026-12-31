# Changelog

All notable changes to Curvafaro are documented in this file.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added
- **Linux OpenGL/GLX GPU renderer (`src/gpu/glx*.rs`)**: zero-dep hardware PVR2 3D, GPU YUV422 decode, VRAM texture cache, MSAA, FSR/NIS/Bicubic/Lanczos3/xBRZ/CRT upscalers, FXAA, cinematic FX and overlay compositing via `dlopen("libGL.so.1")`, with CPU fallback when GLX/OpenGL 3.3 is unavailable.
- **RecompLauncher profile (`recomplauncher.json`)**: launcher upscaler choices now include Lanczos3, xBRZ Smooth and CRT Scanline; Linux minimum lists OpenGL 3.3 with CPU fallback.

## [0.2.13] - 2026-12-31

### Added
- **GPU post-FX & CRT polish (`src/gpu/d3d11_part_02.rs`)**: curved CRT tube with phosphor grille, sharpness-driven scanlines, halation and vignette; cinematic FX adds wide highlight streaks and a gentle vignette.
- **Launcher graphics & GUI (`crates/curvafaro-launcher/src/gui_part_01.rs`, `gui_part_02.rs`)**: upscaler dropdown offers Lanczos3, xBRZ and CRT Scanline too; version footer; headless GUI test for the Rust-install checkbox.

### Fixed
- **Launcher bootstrap cache (`crates/curvafaro-launcher/src/runner.rs`)**: cached bootstrap binary is reused before checking for Cargo; GUI Verify now honors the Rust-install checkbox.
- **Linux window focus (`src/win_stub.rs`, `src/win_stub_pad.rs`)**: clears held key state on FocusOut so controls cannot stick after Alt-Tab.
- **Linux audio fallback (`src/audio.rs`)**: probes spawned `pacat`/`aplay` briefly and tries the next backend when the process exits immediately.
- **VMU saves (`src/dc/vmu.rs`)**: keeps unique `.bak.N` backups when an earlier backup exists; rejects out-of-range block reads instead of wrapping to block 0.
- **Overlay & DMA (`src/settings_part_03.rs`, `src/dc/mem_part_03.rs`)**: blends only the cached non-transparent overlay rectangle; G2 DMA copies across RAM/VRAM/AICA regions in chunks.
- **Installer checksum (`crates/curvafaro-launcher/src/toolchain.rs`)**: pure-Rust SHA-256 verification without PowerShell/sha256sum dependency, with mismatch test.
- **CLI/UI polish (`src/png.rs`, `src/main_part_04.rs`, launcher picker)**: reject short PNG buffers, skip screenshot panic without canvas, restrict disc picker/validator to `.nrg`/`.cdi`, align README versions.
- **Emulation cleanup (`src/game_part_02.rs`, `src/game_part_03.rs`)**: shared IRQ selection/delivery and PAL workaround helpers between interpreter and AOT loops.

## [0.2.12] - 2026-12-31

### Fixed
- **Pinned portable Rust installer (`crates/curvafaro-launcher/src/toolchain.rs`)**: downloads rustup `1.29.4` from versioned archive URLs and verifies pinned SHA-256 hashes for Windows and Linux before running.
- **GUI Rust-install consent (`crates/curvafaro-launcher/src/gui*.rs`)**: added "Install portable Rust toolchain if missing" checkbox, passed to Prepare and Play.
- **Audit release path (`src/main_part_05.rs`)**: ignores local runtime `recompdata/` directory during release audit.

### Performance & Maintenance
- **CPU overlay blend (`src/settings_part_03.rs`)**: fixed-point scaling and integer alpha blending instead of per-pixel divisions (with unit test).
- **Disc geometry cache (`src/disc_part_01.rs`)**: persists under `recompdata/cache/disc-geometry.tsv` even without launcher env variables; ignored by git.
- **Modularity**: split all source files over 600 lines into included part files (all source modules now <=600 lines).
- **Docs**: aligned README/TODO roadmap with shipped `v0.2.5` GPU features; updated status version.

## [0.2.11] - 2026-12-31

### Fixed
- **Windows GNU build path (`src/launcher.rs`)**: strip the `\\?\` verbatim prefix from the canonicalized build root before running Cargo, fixing MinGW `ld: cannot open output file \\...\build_script_build.exe: No such file or directory` during `curvafaro-launcher prepare` (issue #1).

## [0.2.10] - 2026-12-31

**Repository audit fixes: safer disc loading and verification, verified Rust installer downloads, protected VMU saves, faster I/O and software overlay, and dead-code cleanup.**

### Fixed
- **Disc boot safety (`src/game.rs`, `src/verify.rs`)**: `Game::boot` now refuses unknown `1ST_READ.BIN` hashes and oversized images that do not fit guest RAM instead of panicking.
- **`--verify-disc` exit code (`src/main.rs`, `src/verify.rs`)**: unreadable or unrecognised copies now return exit code 1 so launcher verification fails correctly.
- **Rust toolchain download (`crates/curvafaro-launcher/src/toolchain.rs`)**: installers are verified against their official SHA-256 checksum before execution; `play` and `verify` honor `--install-rust` instead of forcing installation.
- **VMU saves (`src/dc/vmu.rs`)**: unreadable saves are preserved as `.bak` before formatting, writes are atomic, and disk flushes happen once per completed 512-byte block (plus on last error/drop). Save path now matches `recompdata` when no data env is set.
- **Atomic settings writes (`src/settings.rs`, `crates/curvafaro-launcher/src/config.rs`)**: temp file + rename prevents truncated settings after a crash.
- **Translation cache (`src/launcher.rs`)**: includes `src/main.rs` in translation identity so seed changes invalidate cached crates.
- **Stale docs/packaging (`README.md`, `recomplauncher.json`, `tools/package-release.*`)**: docs and manifest describe the launcher Easy Setup flow; legacy scripts delegate to the launcher packaging scripts.

### Performance
- **Software overlay (`src/main.rs`, `src/settings.rs`, `src/canvas*.rs`)**: reuses one scratch canvas and the cached ARGB overlay, blending in place instead of allocating/copying per frame.
- **Disc geometry cache and reads (`src/disc.rs`)**: caches detected sector layout (`cache/disc-geometry.tsv`) and reads sectors with one seek/reused buffer.
- **GD-ROM, G2 DMA and AICA DMA (`src/dc/bios.rs`, `src/dc/mem.rs`)**: bulk sector reads into RAM and region copies instead of per-byte loops; zero-fill AICA DMA in one slice.
- **Interpreter histogram (`src/dc/cpu.rs`)**: bounded at 4096 entries.
- **Cleanup**: removed dead launcher backend code, `runtime_backend` setting, `--setup`/`--launcher-start` paths, and merged duplicate translator discovery; moved `write_wav` behind tests.

## [0.2.9] - 2026-12-30

**F9 overlay layout fix (no more overlap with `RESUME GAME`), smoother AICA audio buffering, GPU YUV422 shader decode, SH-4 `XMTRX` camera motion vectors (`R16G16_FLOAT`), optional `StreamlineBridge`, and verified disc checksums.**

### Added (2026-12-30)
- **GPU YUV422 texture decoding (`src/dc/pvr2_ta.rs`, `src/gpu/d3d11.rs`)**: `GpuTexture::is_yuv` packs raw `[Y, U, V, 255]` bytes for non-VQ YUV422 textures (`fmt == 3 && !vq`) so `ps_pvr2` decodes Dreamcast BT.601 RGB directly on the GPU shader (flag bit `1024u`). Verified on real D3D11 hardware via `d3d11_gpu_decodes_yuv422_texture_on_shader`.
- **SH-4 `XMTRX` camera motion vectors (`src/gpu/motion.rs`, `src/gpu/d3d11.rs`, `src/main.rs`)**: extracts Sega GT's live orthonormal 3D view matrix from `XMTRX`, promotes affine view matrices through a `4:3` perspective projection (`FOV 55°`, D3D `[0, 1]` depth), and writes per-pixel UV motion vectors into a live `DXGI_FORMAT_R16G16_FLOAT` target using a `R32_TYPELESS` (`D32_FLOAT` DSV + `R32_FLOAT` SRV) depth buffer. Includes opt-in `SEGAGT_PROBE_CAMERA=1` sampler.
- **Optional `StreamlineBridge` (`src/gpu/d3d11.rs`)**: dynamically loads `sl.interposer.dll` (`slInit`, `slIsFeatureSupported`, `slShutdown`, `FreeLibrary` on `Drop`) and exposes `motion_srv()` / `depth_srv()`, with zero external crates and clean FSR fallback when the DLLs are absent.
- **Disc documentation (`README.md`)**: documents exact required disc image (`Sega GT.nrg` MD5 `22f80a249b5d7448a6aa1adad3e73780`, CRC32, SHA-256, `1ST_READ.BIN` hashes), what is not required, and quick verification commands.

### Fixed (2026-12-30)
- **F9 overlay overlap (`src/settings.rs`)**: dynamically computes row height (`row_h`) above `RESUME GAME [ENTER]` on every tab so the 12-row `GRAPHICS` page never overlaps `GPU ADAPTER` / `RESUME GAME` / footer. Added regression test `settings_overlay_rows_fit_above_resume_on_every_page`.
- **16:9 label clarity (`src/settings.rs`)**: renamed `16:9 (NO STRETCH)` to `16:9 (ZOOM/CROP)` so users know filling 16:9 from a 4:3 frame trims top/bottom HUD edges; `4:3 (ORIGINAL)` keeps 100% of the HUD uncropped.
- **Audio crackling cushion (`src/audio.rs`)**: raised `TARGET_MS` (`70 -> 120`), `HIGH_WATER_MS` (`120 -> 200`), and softened `MAX_STRETCH` (`1.5 -> 1.25`) to prevent harsh pitch-drop crackling during short Windows frame-time stalls.

### Still Queued (`v0.3.0`)
- Full Streamline/DLSS evaluation (requires external NVIDIA `sl.interposer.dll` + `nvngx_dlss.dll` SDK runtime) and Linux Vulkan/`wgpu` backend.

## [0.2.8] - 2026-12-30

**Hardware MSAA (2x/4x), zero-stretch 16:9 mode, D3D11 batch state deduplication, faster Linux X11 scaling, and +512 newly discovered SH-4 AOT functions (`9,657` total, fixing `0x8c151256`).**

### Added (2026-12-30)
- **Hardware MSAA (`2x` / `4x`) (`src/gpu/mod.rs`, `src/gpu/d3d11.rs`, `src/settings.rs`)**: multisampled D3D11 render target and `D32_FLOAT` depth buffer using verified Windows SDK vtable slots (`CheckMultisampleQualityLevels` = 30, `ResolveSubresource` = 57), with `MSAA: < OFF | 2X | 4X >` in `F9 -> GRAPHICS` and `SEGAGT_MSAA`.
- **Streamline/DLSS export probe (`src/gpu/d3d11.rs`)**: `probe_dlss_runtime` now verifies exported `slInit` and `slIsFeatureSupported` entry points via `GetProcAddress` when `sl.interposer.dll` is present, avoiding false positives.
- **SH-4 AOT discovery (`src/sh4/discover.rs`, `src/main.rs`, `src/bin/diag.rs`, `src/launcher.rs`)**:
  - Discovers GCC-scheduled callee-saved pushes (`mov.l r8..r14,@-r15`) immediately after `rts; <delay>` (fixing **`0x8c151256`**) and when another push or `sts.l pr,@-r15` follows two instructions later (`0x8c140a14`, `0x8c1bd360`, `0x8c193e90`).
  - Allows `after_rts` skipping a single `0x0009` alignment pad and `sts.l pr,@-r15` followed by `fmov.s @r0,frN` / `mov.l @(disp,rM),rN` (`0x8c140a24`, `0x8c16908e`).
  - Raised `scan_seeds` / `MAX_FUNCTIONS` limit to `25,000`, bringing translated coverage from `9,145` to **`9,657` functions** (+512).

### Fixed & Optimized (2026-12-30)
- **16:9 without stretching (`src/gpu/d3d11.rs`, `src/settings.rs`)**: `AspectMode::Ratio16x9` now applies a centered vertical zoom (`uv_scale_y`) in `ps_upscale` instead of stretching 4:3 horizontally by +33% (labeled `16:9 (NO STRETCH)` in `F9 -> GRAPHICS`).
- **D3D11 GPU engine optimization (`src/gpu/d3d11.rs`)**: deduplicates per-batch `scissor`, `depth`, `blend`, `SRV`, `sampler`, and `cb_batch` `Map/Unmap` updates across consecutive draws, and uses zero-allocation `tex_cache.retain(...)` for eviction.
- **Linux X11 software scaler optimization (`src/win_stub.rs`)**: replaced per-pixel integer divisions with 16.16 fixed-point DDA stepping and duplicate-row `copy_within`.
- **Car & scene upscaling quality (`src/gpu/d3d11.rs`)**: upgraded `FSR/RCAS` with a compact diagonal edge-directed base before sharpening, and added local `[mn, mx]` anti-ringing clamps to `Bicubic` and `NIS` to keep car silhouettes, decals, and specular highlights crisp without halos.

### Still Queued (`v0.3.0`)
- GPU YUV422 texture decoding path, full NVIDIA Streamline/DLSS SDK integration (requires external `sl.interposer.dll` + `nvngx_dlss.dll` and motion vectors), and Linux Vulkan/`wgpu` backend.

## [0.2.7] - 2026-12-30

**ESC pause modal and D3D11 GPU rendering upgrades: Anisotropic 16x, Lanczos3, xBRZ-style edge smoothing, CRT scanline/shadow-mask, and FXAA post-process.**

### Added (2026-12-30)
- **ESC pause modal (`src/settings.rs`, `src/main.rs`)**: pressing `ESC` now opens a centered pause overlay (`RESUME GAME`, `SETTINGS (F9)`, `QUIT GAME`) instead of exiting immediately; pressing `ESC` again resumes, `F9` opens full settings, and `QUIT GAME` exits cleanly.
- **Anisotropic 16x filtering (`src/gpu/d3d11.rs`, `src/settings.rs`)**: adds a hardware `D3D11_FILTER_ANISOTROPIC` (`max_anisotropy = 16`) sampler for filtered 3D scene textures (default `ON`, toggleable in `F9 -> GRAPHICS` and persisted in `game-settings.toml`, env `SEGAGT_ANISO_16X`).
- **New GPU upscaling / filter shaders (`src/gpu/mod.rs`, `src/gpu/d3d11.rs`, `src/settings.rs`)**:
  - `LANCZOS3` (6×6 separable windowed-sinc with ringing clamp),
  - `XBRZ SMOOTH` (luminance-weighted diagonal edge-aware smoothing),
  - `CRT SCANLINE` (horizontal scanlines + subtle RGB shadow-mask triad + gentle vignette),
  - `FXAA` post-process pass (default `OFF`, toggleable in `F9 -> GRAPHICS`, env `SEGAGT_FXAA`).
- **Tests**: extended `d3d11_gpu_compiles_shaders_renders_3d_scene_and_upscales_fsr` to compile and execute `Lanczos3`, `CrtScanline`, `Xbrz`, `FXAA`, and `aniso_16x` on the real D3D11 GPU, plus unit tests for the ESC pause modal and settings round-trip.

### Still Queued (`v0.2.8` / `v0.3.0`)
- Hardware MSAA multisampled render target + resolve, GPU YUV422 video decoding path, NVIDIA Streamline/DLSS SDK integration (`slInit`/`slEvaluate`/`nvngx`), and Linux Vulkan/`wgpu` backend.

## [0.2.6] - 2026-12-30

**Large-stack-frame AOT prologue discovery (`0x8c0a9344` in Driver's Test / License selection) and expanded end-to-end menu/track verification.**

### Fixed (2026-12-30)
- **Large-stack-frame AOT discovery (`src/sh4/discover.rs`)**: `scan_seeds` now discovers `sts.l pr,@-r15; mov.w/l @(disp,pc),r0; add r0,r15` prologues (fixing the `0x8c0a9344` stop when entering License / Driver's Test selection). Added unit test `scan_seeds_discovers_large_sp_alloc_prologue_like_0x8c0a9344`.
- **Expanded verification on `sega-gt-eu-1.000` (all zero AOT stops, `bad=0`)**:
  - **Driver's Test — Regulation (Extra Class Suzuki Sport)** 3D car preview + reflection (`polys=206, tris=2406, textures=15, audible=717,872`).
  - **Driver's Test — Snowy Mountain** full 3D track intro flyover at `15B` instructions (`polys=1376, sprites=6, tris=5740, textures=63, audible=1,018,468`).
  - **Race Session QUALIFY — Deep Rock Road** 3D track map & records (`polys=278, tris=2217, audible=374,374`).
  - **Car Dealer — Alfa Romeo 145 1.6 T.SPARK 16V** (`polys=318, tris=632, textures=10, audible=460,264`).

### Known Limitations
- **DLSS / Streamline (`src/gpu/d3d11.rs`)**: `probe_dlss_runtime()` only checks for `sl.interposer.dll`; Streamline (`slInit` / `slEvaluate` / `nvngx`) is not yet wired into the D3D11 backend, so NVIDIA GPUs currently fall back to FSR.

## [0.2.5] - 2026-12-30

**Root-cause diagnosis of `0x8c099184` dangling pointer, non-destructive guard, and tiny-leaf AOT discovery (`0x8c196292` during Memory Card Save).**

### Fixed (2026-12-30)
- **Tiny-leaf AOT discovery (`src/sh4/discover.rs`)**: `scan_seeds` now discovers 2-instruction leaf helpers immediately after `rts; <delay>` (e.g. `add r5,r4; rts; mov.w r6,@r4` at `0x8c196292`, fixing the Memory Card Save AOT stop). Total translated functions for `sega-gt-eu-1.000` increased from `8,908` to `9,118`.
- **Non-destructive `0x8c099184` guard (`src/game.rs`)**: traced the root cause via hardware watchpoints and disassembly — `0x8c042a96` allocates `0x8c80ed60` via `syMalloc`, `0x8c042c82` registers `*0x8c5533b8 = 0x8c80ed60` via `0x8c0991ee`, and the splash teardown (`0x8c0432dc`) frees `0x8c80ed60` via `syFree` without clearing `*0x8c5533b8`. CRI Sofdec then legitimately allocates that freed region for the intro FMV Y-plane (`0x10..0x59` bytes). The guard now returns `r0 = 0` directly without mutating guest RAM inside Sofdec's buffer.

## [0.2.4] - 2026-12-30

**Unblocks Championship → Race → Official Race and My Garage → Memory Card → Save (`0x8c099184` guard + `0x8c09b970`/`0x8c09b97c` leaf SP-disp prologue discovery).**

### Fixed (2026-12-30)
- **Leaf SP-disp AOT discovery (`src/sh4/discover.rs`)**: `scan_seeds` now discovers `add #-N,r15; mov.l rN,@(disp,r15)` (`0x1F__`) leaf functions right after `rts; nop` or a 4-byte aligned P1 literal pool word (fixing Official Race stops `0x8c09b970` and `0x8c09b97c`).
- **Temporary `0x8c099184` black-screen guard (`src/game.rs`)**: when `0x8c099184` reads an invalid table count (`> 0x10000`, caused by CRI Sofdec reusing `0x8c80ed60` for its FMV Y-plane after boot), clears `count` to `0` so both **Championship → Race → Official Race** and **My Garage → Memory Card → Save** exit the 825M-iteration black-screen loop and continue normally (Memory Card Save reaches the `YES / NO` dialog cleanly).

## [0.2.3] - 2026-12-30

**Leaf SP-store AOT prologue discovery (`0x8c09978c` in Championship → Car Select) and updated README clarifying that `Play` launches the native game directly.**

### Fixed (2026-12-30)
- **Leaf SP-store AOT discovery (`src/sh4/discover.rs`)**: `scan_seeds` now discovers `add #-N,r15; mov.l rN,@r15` (`0x2F_2`) leaf functions right after `rts; nop` or a 4-byte aligned P1 literal pool word (fixing Championship → Car Select stop `0x8c09978c`).
- **README `Play` button wording (`README.md`)**: clarified that RecompLauncher's `Play` button runs `curvafaro-launcher play --disc={input:game}` (`"opens": "game"`), launching `segagt --native-window` directly into the recompiled game (not a diagnostic screen or practice fallback).

### Known Issues
- Championship → Race → Official Race can spin in `0x8c0991a2 ↔ 0x8c0991cc` when the shared arena `0x8c80ed60` still holds CRI Sofdec Y-plane bytes from the intro FMV.

## [0.2.2] - 2026-12-30

**Zero-dependency native Linux X11 window (`dlopen("libX11.so.6")`) and live Linux 44.1 kHz stereo audio (`pacat` PulseAudio/PipeWire with `aplay` ALSA fallback).**

### Added (2026-12-30)
- **Linux audio output (`src/audio.rs`)**: streams 44.1 kHz stereo `s16le` PCM to `pacat` (PulseAudio/PipeWire) with automatic `aplay` (ALSA) fallback, adaptive linear stretch (`1.0x–1.5x`), wall-clock pacing (`120 ms` high-water), and live `F9` Master Volume / Mute. Zero extra crate or `-dev` library dependencies.
- **Native Linux X11 window (`src/win_stub.rs`)**: runtime `dlopen("libX11.so.6")` window with `XCreateImage`/`XPutImage` framebuffer presentation (nearest scaling on resize), `WM_DELETE_WINDOW` close handling, `_NET_WM_STATE_FULLSCREEN` toggle, and full keyboard→Maple / `F9` bindings matching Windows. Automatically returns `None` when headless (`--screenshot`, `--self-test`, CI, or unset `DISPLAY`).

## [0.2.1] - 2026-12-30

**Full AICA audio unlocked (`audible=0 -> 93,096` on FMV and `key_ons=2 -> 32, audible=137,182` through 3D `5.6B`) by fixing three ARMv4T decoder bugs, plus `0x8c02318c` AOT discovery (`8,815` translated functions).**

### Fixed (2026-12-30)
- **ARM7 `STRH`/`LDRH` with positive offset (`src/dc/arm7.rs`)**: `zero_branch` previously routed any halfword transfer with `U=1` (bit 23 set) to `multiply_long` instead of `halfword_transfer`, dropping every `STRH Rd, [Rn, #0x24]` / `#0x28` write from Sega GT's ARM7 sound driver (including `DISDL` and `IMXL`). Now routes `0b1011 | 0b1101 | 0b1111` to `halfword_transfer` regardless of `U`, and reserves `multiply_long` for `0b1001` with bit 23 set.
- **ARM7 `halfword_transfer` immediate decoding (`src/dc/arm7.rs`)**: fixed inverted/wrong bit check (`bit 22` `I` selects immediate vs register, not `bit 21` `W`) and corrected the 8-bit immediate offset formula to `((insn >> 4) & 0xF0) | (insn & 0x0F)` (ARMv4T A5.3).
- **ARM7 `load_store` scaled register offsets (`src/dc/arm7.rs`)**: applied barrel-shift (`shift_kind`, `shift_imm`) when `I=1` (`bit 25`), fixing indexed byte/word channel writes (e.g. `STRB r3, [r0, r4, lsl #7]`).
- **`sts.l pr,@-r15; mova` AOT prologue discovery (`src/sh4/discover.rs`)**: discovers `0x8c02318c` and similar prologues automatically (`8,721 -> 8,815` translated functions), clearing the scripted `MODE SELECT -> down -> A` run past `5.6B` (`polys=3118, tris=17467, textures=123, bad=0`).

## [0.2.0] - 2026-12-30

**AICA 44.1 kHz stereo mixer, zero-dependency Windows `waveOut` audio output wired to `F9` Master Volume/Mute, and leaf-prologue AOT discovery (`0x8c0a89ba`).**

### Added (2026-12-30)
- **AICA 64-channel sample mixer (`src/dc/aica.rs`, `src/dc/mem.rs`)**: mixes PCM16, PCM8, and Yamaha 4-bit ADPCM (with loop-state save/restore) from the 2 MB wave memory into a 44.1 kHz stereo `i16` output queue (`out`), applying `MVOL`, `TL`, envelope attenuation (`att_lut`), `DISDL` (with dry fallback to `IMXL` for DSP-only channels), and Flycast-verified `DIPAN` direction (`bit 4` set attenuates right; `(~pan) & 0xF` attenuation index).
- **Windows `waveOut` host audio output (`src/audio.rs`, `src/main.rs`, `src/bin/diag.rs`, `src/settings.rs`)**: zero-dependency WinMM `waveOut` streaming backend with adaptive linear stretch (`1.0x–1.5x`) on underrun, 120 ms high-water pacing, and live `F9` Master Volume (square-law gain) + Mute control.
- **Audio diagnostics (`src/boot.rs`)**: logs `audible` stereo frame count and `mvol` alongside `AICA key_ons`.

### Fixed (2026-12-30)
- **Leaf SP-alloc AOT prologue discovery (`src/sh4/discover.rs`)**: `scan_seeds` now discovers `add #-N,r15; mov r15,rN` leaf functions right after `rts; nop` or a 4-byte aligned P1 literal pool word (fixing Championship stop `0x8c0a89ba`).
- **Frame pacing on native GPU window (`src/game.rs`)**: `run_native_fast` with `stop_on_frame` now breaks on VBlank frames only instead of splitting 50 Hz frames on every TA render.

### Known Issues
- During Sega GT boot/FMV (`1.6B`–`5.25B`), CRI Sofdec channels `56`/`57` carry active PCM16 waveforms (`tl=0`, `eg=0`, `mvol=15`) but the ARM7 driver leaves `DISDL=0` and `IMXL=0` (`audible=0`); tracing the missing `DISDL` write is the next audio fix.
- One scripted `MODE SELECT -> down -> A` path stops at untranslated `0x8c02318c` (`sts.l pr,@-r15; mova`).

## [0.1.7] - 2026-12-30

**Championship and Single Race no longer stop on untranslated code, and 3D scenes stop re-decoding every texture every frame.**

### Fixed (2026-12-30)
- **AOT discovery of 2-byte aligned functions (`src/sh4/discover.rs`)**: SH-4 instructions are 16-bit aligned, so prologues at `...2/6/a/e` (e.g. Championship `0x8c0ad866`) were never seeded. `scan_seeds` now scans every halfword for `sts.l pr,@-r15` + stack alloc / callee-saved push prologues, deduplicated against the previous word (`6,914 -> 8,721` translated functions).
- **Small switch tables (`bounded_braf_table_targets`)**: bounds loaded with `MOV #imm,Rn` and compared with `CMP/HI` are now enumerated (fixed the 20-case mode dispatcher at `0x8c054e12` / Championship stop `0x8c054e70`).
- **Attract-mode / Championship stop `0x8c070804`**: `sts.l pr` + `add #-N,r15` prologues are seeded; seed limit raised `6000 -> 15000`.
- **3D FPS collapse at Car Select / race track (`src/dc/mem.rs`, `src/dc/pvr2_ta.rs`, `src/gpu/d3d11.rs`)**: VRAM is tracked in 256 x 32 KB dirty pages plus a palette generation; decoded textures are cached as `Arc<GpuTexture>` with a `content_gen` stamp, so unchanged textures skip CPU decode, FNV hashing and `UpdateSubresource` (previously ~18 MB decoded + hashed per frame with 71 textures).
- **AOT stops no longer look like a crash (`src/main.rs`)**: the native window stays open showing the stop reason, PC and registers; the same report is printed and written to `{data}/logs/last-stop.txt`.

## [0.1.6] - 2026-12-30

**Default to native x86-64 execution on direct double-click launch** (`37.8+ FPS` across 1,651 frames instead of falling back to the 7–10 FPS interpreter when `--native-window` is omitted) + structured release roadmap across `README.md`, `TODO.md`, and Beads.

### Fixed (2026-12-30)
- **Direct launch uses compiled native x86-64 AOT by default (`src/main.rs`)**:
  - Launching a locally compiled `segagt.exe` directly (e.g. double-clicking without `--native-window`) previously fell back to `g.run(steps)` (7–10 FPS) instead of `g.run_native_frame(steps)`. When `gen::is_compiled()` is true and neither `--screenshot` nor `--self-test` is requested, `segagt` now always starts in native x86-64 AOT mode (`37.8 FPS` measured over 6.59B instructions / 1,651 frames in D3D11 window).
  - Added an explicit `NATIVE x86-64` indicator to the window title bar so the active execution mode is always visible at a glance.

### Documentation (2026-12-30)
- Added structured release roadmap (`v0.1.7` → `v0.2.0` → `v0.2.5` → `v0.3.0` → `v0.4.0`) synchronized across `README.md`, `TODO.md`, and Beads (`pietr-uuew.10`–`pietr-uuew.14`).

## [0.1.5] - 2026-12-30

**6.2x faster native x86-64 AOT runtime (`1.5B` steps: `51s–59s → 8.88s`, ~169M SH-4 steps/sec)**, clean CRI Sofdec FMV playback (fixed SH-4 `SWAP.B` bug + live D3D11 VRAM texture refresh), and clean black screen transitions between splashes/FMVs/menus.

### Fixed (2026-12-30)
- **CRI Sofdec MPEG-1 video corruption (`src/dc/cpu.rs`, `src/sh4/emit.rs`)**:
  - Fixed SH-4 `SWAP.B Rm, Rn` (`6nm8`) in both AOT codegen and the SH-4 core: real SH-4 hardware swaps only the lower two bytes and preserves the upper 16 bits (`(v & 0xFFFF_0000) | ((v & 0x00FF) << 8) | ((v >> 8) & 0x00FF)`), whereas Curvafaro previously swapped all four bytes, breaking the standard `SWAP.B; SWAP.W; SWAP.B` 32-bit big-endian bitstream refill in CRI Sofdec's MPEG-1 decoder (green/purple horizontal rainbow bars and checkerboard).
  - Fixed `MovBLoadInc` / `MovLLoadInc` when destination and source register are identical (`n == m`).
  - Added regression test `swap_b_preserves_upper_half_and_bswap32_idiom_matches_sh4`.
- **Stale Direct3D 11 GPU textures on VRAM updates (`src/gpu/d3d11.rs`)**:
  - Switched cached GPU textures from `D3D11_USAGE_IMMUTABLE` to `D3D11_USAGE_DEFAULT` with 8-byte-chunked FNV-1a content hashing and in-place `ID3D11DeviceContext::UpdateSubresource` refresh when VRAM pixels change at the same address (FMV frames, dynamic UI, transitions).
  - Added GPU regression test `d3d11_gpu_updates_cached_texture_when_vram_pixels_change`.
- **Diagnostic overlay flash between scenes (`src/main.rs`, `src/view.rs`)**:
  - Stopped flashing the debug status panel (`view::draw`) during blank display transitions between SEGA splash, CRI Sofdec, intro movie, and menus; normal interactive gameplay now presents a clean black frame during PVR2 display blanking.

### Improved (2026-12-30)
- **Native x86-64 AOT throughput (`51s–59s → 8.88s` at `1.5B` instructions, `~6.2x` speedup)**:
  - **Intra-function AOT loops (`src/sh4/emit.rs`)**: internal `Fallthrough`/`Branch` edges now stay inside the generated Rust function (`budget = 128` with immediate exit on `cpu.mem.irq_pending()`) instead of returning to the dispatcher on every 4-instruction basic block.
  - **Block-level step & video-clock coalescing (`src/sh4/emit.rs`, `src/dc/mem.rs`)**: coalesced `cpu.steps` and `cpu.mem.tick_video(N)` from once per instruction to once per basic block, with an `#[inline(always)]` `tick_video` fast path.
  - **Inlined RAM/AICA bus & direct O(1) P1 dispatch (`src/dc/mem.rs`, `src/dc/cpu.rs`, `src/dc/fpu.rs`, `src/game.rs`)**: added `#[inline(always)]` RAM fast paths, removed the per-block `HashMap` `aot_cache`, avoided `BTreeMap` `IPRA` lookups in `tmu_interrupt()` when no TMU channel has `UNF|UNIE` set, eliminated double `arm7_read32` fetches, added `run_native_fast` using `gen::p1_table()` directly with batched ARM7 stepping, capped `ta_fifo` growth, and compiled both `segagt-core` and `segagt-recomp` at `opt-level = 3`.
  - **Zero-churn HUD/overlay rendering (`src/settings.rs`, `src/gpu/d3d11.rs`, `src/main.rs`)**: cached the 640×480 ARGB overlay buffer and GPU upload, skipped redundant CPU `display_frame` decoding when GPU scene rendering is active, and synchronized interactive frames with `run_native_frame`.
- **Documentation & roadmap sync**: updated `README.md`, `TODO.md`, `docs/runtime-performance.md`, `assets/playable-preview-status.svg` (8/10 gates, 80%), and `assets/progress.svg`.

## [0.1.4] - 2026-12-29

**8.4x faster local native x86-64 AOT compilation (`19m 33s → 2m 19s` cold, `0.3s` warm runtime rebuilds)** via 32-crate parallel compilation and a decoupled `segagt-core` library crate.

### Improved (2026-12-29)
- **Multi-crate parallel local AOT workspace (`src/launcher.rs`, `src/main.rs`, `src/dc/`, `src/sh4/emit.rs`)**:
  - Decoupled `segagt-core` (`dc`, `disc`, `sh4`, `sha256`) from `gen` via startup `register_aot_lookup(gen::lookup)` (`split-gen` feature) and public FPU/CPU AOT helpers.
  - Updated `--launcher-prepare` to translate the 6,914 SH-4 functions round-robin into **32 parallel library crates** (`gen_crates/part_000..part_031`), so Cargo runs lexing, parsing, typechecking, MIR, and LLVM codegen concurrently across all CPU cores (`19m 33s → 2m 19s` measured cold `--release` build on Windows).
  - Tracked `translation.stamp` independently of runtime/UI/version changes so updating `gpu/`, `settings.rs`, `win.rs`, `main.rs`, or the app version preserves all 32 compiled `.rlib` crates and rebuilds in seconds (`0.3s` measured cache-preserved pass).

## [0.1.3] - 2026-12-29

Zero-prerequisite local native x86-64 AOT compilation: automatic portable Rust toolchain installer (`--install-rust`) on Windows and Linux (no manual Rust or Visual Studio Build Tools install required).

### Added (2026-12-29)
- **Zero-prerequisite portable Rust toolchain (`crates/curvafaro-launcher/src/toolchain.rs`, `src/launcher.rs`, `recomplauncher.json`)**:
  - Added RecompLauncher Easy Setup option `rust` (`--install-rust`, enabled by default) and automatic portable toolchain bootstrapping in `curvafaro-launcher`.
  - When `cargo` is missing on the player's machine, downloads and installs a self-contained portable Rust toolchain (~250 MB, no administrator rights, `--no-modify-path`) inside `{data}/toolchain/` (`CARGO_HOME` + `RUSTUP_HOME`).
  - Uses `x86_64-pc-windows-gnu` on Windows (bundles its own MinGW linker, eliminating the need for Visual Studio C++ Build Tools) and `https://sh.rustup.rs` on Linux/Unix.
  - Updated `src/launcher.rs` to honor the `CARGO` environment variable so local AOT builds seamlessly use the portable toolchain when installed.

## [0.1.2] - 2026-12-29

**Milestone: Strict Native x86-64 AOT (`segagt --native`, zero interpreter fallback) reaches `MODE SELECT`, 3D `PEUGEOT 206 XS`, and the 3D `DEEP ROCK ROAD` Race Track!** Plus all-in-one native launcher cleanup (no interpreter preview selector in GUI or `recomplauncher.json`).

### Added & Fixed (2026-12-29)
- **Full Native x86-64 AOT path verified to `10.5B` instructions (`pietr-uuew.5`)**:
  - Completed full `10.5B` VMU-enabled AOT audit (`0` unemitted SH-4 opcodes, `1` remaining missing function: VMU completion callback `0x8c054598`) and added `0x8c054598` to `functions.extra` (`6,914` translated functions across `325` modules).
  - Verified strict `--native` (`--release`, zero interpreter fallback) continuously through **`10,500,000,109` guest instructions (`2,120,433,464` translated native x86-64 blocks, `bad=0`, `In esecuzione`)**:
    - `2.2B`: authentic **Sega GT Title Screen** (`461,995,274` native blocks, `bad=0`)
    - `3.2B`: authentic **`MODE SELECT` Main Menu** with VMU enabled (`682,422,617` native blocks, `bad=0`)
    - `5.6B`: authentic **3D `PEUGEOT 206 XS` Car Select** with floor reflection (`1,134,149,551` native blocks, `2,133` tris, `17` textures, `bad=0`)
    - `10.5B`: authentic **3D `DEEP ROCK ROAD` Race Track** (`2,120,433,464` native blocks, `render=1266`, `polys=1311`, `sprites=6`, `tris=7158`, `textures=71`, `vmu_r=90`, `AICA key_ons=10`, `bad=0`)
- **All-in-one Native x86-64 Launcher (`crates/curvafaro-launcher`, `recomplauncher.json`)**:
  - Removed the `Interpreter preview (diag)` option from the launcher GUI and `recomplauncher.json`: clicking **Play Sega GT** now always builds/launches the single native x86-64 AOT executable (`segagt --native-window`) with hardware Direct3D 11 GPU acceleration, `1x`–`4K` upscaling (FSR/RCAS, NIS, Bicubic, Bilinear, Nearest, dynamic DLSS probe), XInput gamepad, VMU saves, and interactive `F9` overlay.
  - Silenced noisy Rust dead-code warnings during local end-user AOT builds (`RUSTFLAGS=-Awarnings`) so the launcher Activity log stays clean and readable.

## [0.1.1] - 2026-12-29

Hardware GPU 3D PVR2 rendering & upscaling (`pietr-uuew.9`) plus interactive in-game `F9` settings overlay & XInput gamepad support (`pietr-uuew.8`), keeping root `Cargo.toml` at **zero external dependencies** for offline local AOT builds.

### Added (2026-12-29)
- **Hardware Direct3D 11 GPU 3D PVR2 renderer & upscaling (`src/gpu/`, `src/dc/pvr2_ta.rs`, `pietr-uuew.9`)**:
  - Added structured PVR2 TA scene extraction (`TaScene`, `GpuVertex`, `GpuBatch`, `GpuTexture`, `extract_scene`) on `STARTRENDER`; when GPU mode is active (`gpu_scene_only = true`), CPU per-pixel rasterization is bypassed completely.
  - Built a zero-dependency native Windows Direct3D 11 GPU backend (`d3d11.dll`, `dxgi.dll`, `d3dcompiler_47.dll`) that selects the highest-VRAM hardware GPU adapter (verified on NVIDIA GeForce RTX 4060 Laptop GPU) and compiles HLSL shaders at runtime:
    - **Pass 1 (3D PVR2)**: renders Dreamcast Opaque, Punch-Through, and Translucent batches at configurable internal resolution (`1x 640×480`, `2x 1280×960`, `3x 1920×1440`, `4x 2560×1920`, `4K 3840×2160`) with monotonic `1/w` `D32_FLOAT` depth (`GREATER_EQUAL`), VRAM→GPU RGBA8 texture cache, Decal/Modulate/DecalAlpha/ModulateAlpha shading, specular offset color, punch-through alpha discard, TSP blend modes, UV clamp/wrap/flip, and UserTileClip scissor.
    - **Pass 2 (Upscaling & Sharpening)**: GPU post-process upscalers (**FSR / RCAS** 5-tap edge-preserving sharpening, **NIS Sharpen**, **Bicubic** 16-tap Catmull-Rom, **Bilinear**, **Nearest**, plus **DLSS Auto** which dynamically probes NVIDIA Streamline `sl.interposer.dll` and falls back cleanly to FSR/RCAS when absent) with `4:3`, `16:9`, and `Stretch` aspect-ratio viewports and automatic swapchain resize.
    - **Pass 3 (Overlay)**: alpha-blended ARGB overlay and live FPS/GPU HUD composited over the swapchain.
  - Added non-Windows `src/gpu/stub.rs` fallback so Linux x86-64 builds and tests stay green.
- **Interactive in-game `F9` settings overlay, borderless fullscreen & XInput (`src/settings.rs`, `src/win.rs`, `pietr-uuew.8`)**:
  - Upgraded the `F9` in-game settings overlay (wired into both `segagt --native-window` and `diag --window`) with 4 interactive tabs (**GRAPHICS**, **AUDIO**, **CONTROLS**, **GENERAL**), live GPU adapter & DLSS runtime detection readout, instant live switching of renderer, internal 3D resolution, upscaler, sharpness, aspect ratio, VSync, borderless fullscreen, master volume/mute, XInput gamepad enable & stick deadzone, FPS/GPU HUD, 60 FPS cap, VMU read/write counters, and immediate persistence to `{data}/game-settings.toml`.
  - Added dynamic Windows XInput (`xinput1_4.dll` / `xinput9_1_0.dll`) gamepad polling (left stick with configurable deadzone, D-Pad, A/B/X/Y/START, LT/RT analog triggers) merged with keyboard input, plus `Window::set_fullscreen`.
- **Launcher & RecompLauncher `0.1.1` integration**:
  - Added Graphics Renderer (`GPU Hardware (Direct3D 11)` / `CPU Software`), Internal 3D Resolution (`1x`..`4K`), Upscaling Filter (`FSR/RCAS`, `NIS`, `Bicubic`, `Bilinear`, `Nearest`, `DLSS Auto -> FSR`), and `1920x1080` window resolution to `crates/curvafaro-launcher` and `recomplauncher.json` (`system.windows.graphics: { "d3d11": "11.0" }`, `saves` includes `{data}/game-settings.toml`), with timestamp-aware sync so launcher edits and in-game `F9` edits never clobber each other.

## [0.1.0] - 2026-12-29

First RecompLauncher-ready Windows x64 & Linux x86-64 development preview (`curvafaro-0.1.0-windows-x64.zip`, `curvafaro-0.1.0-linux-x86_64.tar.gz`) with dual verified European disc support (`.nrg` and `.cdi`), persistent 128 KB Dreamcast VMU saves (`{data}/saves/vmu_a1.bin`), authentic 3D car & `DEEP ROCK ROAD` track rendering, O(1) native AOT dispatch, and copyable in-launcher logs.

### Added (2026-12-29)
- **Dual verified European disc support (`.nrg` + `.cdi`) & RecompLauncher `0.1.0` standards**:
  - Dynamic ISO9660 sector geometry detection (2048/2336/2352-byte `.nrg`, `.cdi`, `.iso`) and DiscJuggler CDI v2.0/v3.0/v3.5 TOC parser in `src/disc.rs`.
  - Added second verified European copy `Sega GT (Europe)[DCP].cdi` (`sega-gt-eu-1.000-cdi-dcp`, size `798,970,711`, CRC32 `93455a1d`, file SHA-256 `d0567c868aa506f27d3be3b4adf06822bfa174ccbac430bf55256a948894a6e3`, `1ST_READ.BIN` SHA-256 `f09d576d96e55eb94711de902ef250d01f779a0c62f7fe8b5b0bc8ab15b57d6c`) alongside `Sega GT.nrg` (`sega-gt-eu-1.000`, size `809,581,636`, CRC32 `d362ad72`, file SHA-256 `7b4e3c00ffa8109aff7a0ed93b8b7fc328fde38c41d034fb9b0ee76aa2fe175b`, `1ST_READ.BIN` SHA-256 `8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33`). Both copies have 100% identical SH-4 code and share the canonical `functions.extra` manifest key.
  - Updated `recomplauncher.json` (`formats: ["nrg", "cdi"]`, dual `dumps` entries, Windows + Linux programs, full required-file/hash description), `.github/workflows/release.yml` (CI + automated Windows x64 and Linux x86-64 tag releases), `tools/package-recomplauncher.sh`, and `crates/curvafaro-launcher` GUI (in-app "Required files" card with both options & hashes, `.nrg`/`.cdi`/`.iso` picker & auto-detection, selectable Activity log + one-click Copy log button).
- **Persistent 128 KB Dreamcast VMU saves (`src/dc/vmu.rs`)**:
  - Implemented Maple Port A slot 1 Visual Memory Unit (`MFID_1_Storage | MFID_2_LCD | MFID_3_Clock`, `GET_DEVICE_INFO`, `GET_MEDIA_INFO`, `BLOCK_READ`, 4-phase `BLOCK_WRITE`, `GET_LAST_ERROR`) with a standard formatted 200-free-block Dreamcast FAT filesystem persisted atomically to `{data}/saves/vmu_a1.bin` (`RECOMPLAUNCHER_DATA/saves/vmu_a1.bin`).
  - Updated Maple DMA routing in `src/dc/mem.rs` to advertise VMU subdevice 1 (`0x21`) on Port A and return `0xFFFF_FFFF` for unconnected ports/slots.
- **O(1) AOT dispatch table, coarse module packing, and expanded SH-4 AOT coverage**:
  - Replaced `O(log N)` dispatch with a direct-mapped `OnceLock` P1 lookup table (`0x8C00_0000..0x8C20_0000`) plus binary-search fallback; packed generated modules to 25,000 lines (`4,380 → 324` files) and raised default `--prepare --max` from `4000` to `20000` (`6,905` functions).
  - Emitted all remaining SH-4 opcodes observed in the 10.5B boot-to-3D-race audit (`Fipr`, `Ftrv`, `Frchg`, `Fschg`, `Fpchg`, `XorImm`, `Xtrct`, `Movca`, `MovBStoreDec`, `MovWStoreDec`, `Sett`, `Clrt`, `DmuluL`, `DmulsL`, plus `FcmpEq`/context-switch opcodes) and added verified PAL P1 entries (including CRI Sofdec worker thread `0x8c164a38` and RTOS IRQ preemption trampoline `0x8c171f10`) to `functions.extra`.
  - Added `--press` and `--snap` scripted input/capture flags to `segagt --boot`.

### Fixed (2026-12-29)
- **Triple SH-4 3D FPU bug + PVR2 TA framing & empty-EOL (`95f0e10`)**:
  - Fixed `0x__FD` decode collision in `src/sh4/decode.rs` where `Op::Fsca` swallowed `Fschg`, `Frchg`, `Fpchg`, and `Ftrv`; implemented `FRCHG`/`FSCHG`/`FPCHG`, fixed `FIPR` vector indices and `FTRV` alternate-bank `XMTRX`, and fixed `aot_fsca` register masking (`n & 0xE`) in `src/dc/fpu.rs`.
  - Fixed 32B/64B polygon header framing and empty-EOL Store Queue residue handling in `src/dc/mem.rs` and `src/dc/pvr2_ta.rs` (matching Flycast `ta.cpp`).
  - Unblocked authentic 640×480 3D car preview (`PEUGEOT 206 XS`, `tris=2207, bad=0`), rotating 3D `DEEP ROCK ROAD` course diorama (`tris=2251, bad=0`), and **3D `DEEP ROCK ROAD` in-race track** (`polys=1311, tris=7023, textures=71, bad=0`).
- **Release audit cleanliness**:
  - Skipped local indexing folders (`.codegraph`, `graphify-out`) in `collect_files` and aligned `RELEASE-ALLOWLIST.txt` so `segagt --audit-release .` passes cleanly (`77` allowed files, 0 issues).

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
