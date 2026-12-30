# Curvafaro

<p align="center"><img src="assets/branding/curvafaro.png" alt="Curvafaro: una curva costiera e il fascio di un faro" width="280"></p>

<p align="center">
<a href="https://recomplauncher.com"><picture><source media="(prefers-color-scheme: dark)" srcset="https://recomplauncher.com/assets/press/launcher/badge-light.svg"><img alt="Get it on RecompLauncher" src="https://recomplauncher.com/assets/press/launcher/badge-dark.svg" height="48"></picture></a>
</p>
<p align="center">
<img alt="Windows x64: anteprima" src="https://img.shields.io/badge/Windows-x64%20preview-FBC433?labelColor=152C39">
<img alt="Linux x86-64: X11 + audio" src="https://img.shields.io/badge/Linux-x86--64%20X11%20%2B%20audio-62d98a?labelColor=152C39&logo=linux&logoColor=white">
<a href="LICENSE"><img alt="Licenza GPL-2.0-or-later" src="https://img.shields.io/badge/license-GPL--2.0--or--later-FBC433?labelColor=152C39"></a>
<img alt="Serve una copia originale" src="https://img.shields.io/badge/disc-own%20copy-FBC433?labelColor=152C39">
</p>

Progetto non ufficiale per ricompilare *Sega GT* (Dreamcast) in Rust.

Sega GT for the Dreamcast, with its SH-4 program translated to native code and run by a
Rust runtime. Not a remake and not an emulator in the play path: the compiled game runs on
your CPU, and the original hardware around it is replaced by the runtime.

This repository contains **no game data**: no disc image, no assets, no BIOS, and no code
generated from the game. You bring your own copy; the translator reads it, and nothing it
produces is distributed.

> "Sega GT" and "Dreamcast" are trademarks of SEGA Corporation. This project is not
> affiliated with or endorsed by SEGA. See `NOTICE`.

## Status: Strict Native x86-64 AOT plays Single Race with live AICA audio on Windows & Linux (`v0.2.4`)

`v0.2.2` adds a zero-dependency native Linux X11 window (`dlopen("libX11.so.6")`) and
Linux 44.1 kHz stereo audio (`pacat` PulseAudio/PipeWire with `aplay` ALSA fallback) on top
of `v0.2.1`'s **8,815** translated SH-4 functions, ARMv4T audio driver fixes
(`key_ons=32`, **`audible=93,096`** stereo frames during intro FMV, **`137,182`** through
3D `5.6B` with `tris=17,467, bad=0`), and Windows Direct3D 11 / WinMM `waveOut` / `F9` controls.

![Playability roadmap](assets/playable-preview-status.svg)

Strict native x86-64 AOT (`segagt --native`, **zero interpreter fallback**) executes
**10,500,000,109 guest SH-4 instructions** continuously with VMU saves active (`vmu_r=90`,
`AICA key_ons=10`, `bad=0`), at **~169M SH-4 instructions/sec** (`1.5B` boot in **`8.88s`**,
`6.2×` faster than `v0.1.4`), rendering:

- **350M–1.2B instructions (`--native`)**: authentic **`Presented by SEGA®`** and **`MPEG Sofdec Copyright © 1998 CRI`** splash screens (`640×480`, `bad=0`)
- **1.5B–2.1B instructions (`--native`)**: clean **CRI Sofdec intro FMV** (`SWAP.B` 32-bit bitstream refill + live D3D11 VRAM texture refresh fixed in `v0.1.5`, zero rainbow/checkerboard corruption, clean black transitions)
- **2.2B instructions (`--native`)**: authentic **Sega GT Title Screen (`PRESS START BUTTON`)** (`render=319`, `bad=0`)
- **3.2B instructions (`--native`)**: authentic **`MODE SELECT` Main Menu** with 128 KB VMU Memory Card enabled (`render=444`, `polys=184`, `tris=366`, `bad=0`)
- **5.6B instructions (`--native`)**: authentic **3D `PEUGEOT 206 XS` Car Select** with floor reflection (`render=692`, `polys=173`, `tris=2133`, `textures=17`, `bad=0`)
- **10.5B instructions (`--native`)**: authentic **3D `DEEP ROCK ROAD` Race Track** (`render=1266`, `polys=1311`, `sprites=6`, `tris=7158`, `textures=71`, `bad=0`)

Paired with the zero-dependency **Direct3D 11 hardware GPU 3D renderer & upscalers** (`1x`–`4K`,
FSR/RCAS, NIS Sharpen, Bicubic, Bilinear, Nearest, dynamic DLSS Streamline probe), the
interactive **`F9` in-game settings overlay**, **XInput gamepad** support, **32-crate parallel
local AOT compilation** (`19m 33s → 2m 19s`–`4m 43s` cold, `<5s` warm runtime rebuilds), and
the **zero-prerequisite portable Rust toolchain installer** (`--install-rust`). Live driving
controls (Single Race start to finish) and live 44.1 kHz AICA stereo audio via Windows
`waveOut` (wired to `F9` Master Volume / Mute) are now working in `v0.2.1`.

![Curvafaro: 8.815 funzioni SH-4 in 32 crate, 17.467 triangoli 3D, 32 canali audio AICA 44.1 kHz live](assets/progress.svg)

| Step | State | Evidence |
| --- | --- | --- |
| Reads your copy (`.nrg`, `.cdi`, ISO9660) | **works** | `--verify-disc`: `sega-gt-eu-1.000` (`Sega GT.nrg`, `8a6f6340...`) and `sega-gt-eu-1.000-cdi-dcp` (`Sega GT (Europe)[DCP].cdi`, `f09d576d...`), both 1,956,804 bytes |
| Parallel SH-4 → Rust native AOT build | **works** | `--launcher-prepare`: **8,815** SH-4 functions translated into **32 parallel library crates** (`gen_crates/part_000..part_031`) + decoupled `segagt-core` (`-O3`), O(1) direct P1 dispatch, zero-prerequisite portable Rust installer (`--install-rust`) |
| Strict native x86-64 execution (`segagt --native`) | **works (10.5B verified)** | Zero interpreter fallback; **1.5B in 8.88s** (~169M steps/sec, intra-function loops + block coalescing); reaches CRI Sofdec FMV, Title Screen (`2.2B`), `MODE SELECT` (`3.2B`), 3D `PEUGEOT 206 XS` (`5.6B`), and 3D `DEEP ROCK ROAD` track (`10.5B`, `bad=0`) |
| Reads the disc & FlashROM | **works** | GD-ROM `0x11` DMAREAD (`MAX_READ_SECTORS=8192`), `0x10` PIOREAD, `0x13` GETTOC2 (NRG v1/v2 `DAOI`/`ETNF` & DiscJuggler CDI v2/v3), `0x28` GET_VERSION; EU 5-partition FlashROM |
| PVR2 / TA renderer (GPU D3D11 + CPU fallback) | **works (3D + upscaling)** | Zero-dep Direct3D 11 hardware 3D renderer (`src/gpu/d3d11.rs`, `1x`–`4K`, FSR/RCAS, NIS, Bicubic, Bilinear, Nearest, dynamic DLSS probe → FSR fallback, live `UpdateSubresource` VRAM texture refresh) + CPU software fallback; renders up to `DEEP ROCK ROAD` (`polys=1311, tris=7158, textures=71, bad=0`) |
| In-game `F9` settings & XInput gamepad | **works** | Interactive 4-tab `F9` overlay (`GRAPHICS`, `AUDIO`, `CONTROLS`, `GENERAL`) in `segagt --native-window`, borderless fullscreen, dynamic `xinput1_4.dll` controller polling, cached live GPU/FPS/VMU HUD, persisted to `{data}/game-settings.toml` |
| Persistent VMU saves (`{data}/saves/vmu_a1.bin`) | **works** | 128 KB Dreamcast VMU on Maple Port A slot 1 (formatted 200-free-block FAT, `GET_MEDIA_INFO`/`BLOCK_READ`/`BLOCK_WRITE`/`GET_LAST_ERROR`, atomic disk persistence) |
| Controller (Maple bus) | **works (menus & race entry)** | Active-low controller reply verified in Shinobi `PDS_PERIPHERAL[0]` and Sega GT `GetPad(0)`; navigates FMV skip → `PRESS START BUTTON` → `NEW GAME` → `MODE SELECT` → `SINGLE RACE` → `EASY` → `206 XS` → `DEEP ROCK ROAD` → `QUALIFY / AT / GRIP` |
| Desktop launcher & RecompLauncher SDK | **works** | All-in-one native `crates/curvafaro-launcher` (`eframe` GUI + CLI `prepare`/`play`/`verify`), schema-validated `recomplauncher.json` (`start.opens = "game"`), GitHub Actions Windows x64 + Linux x86-64 releases |
| ARM7 / AICA & host audio | **works (`v0.2.2`, Windows + Linux)** | ARMv4T `STRH`/`LDRH`/scaled-register fixes wake up Sega GT's sound driver (`key_ons=2 -> 32`, `audible=93,096` at `1.9B` FMV, `137,182` at `5.6B`); 64-ch PCM16/PCM8/ADPCM mixer (`src/dc/aica.rs`) + zero-dep Windows WinMM `waveOut` and Linux `pacat`/`aplay` (`src/audio.rs`) wired to `F9` Master Volume & Mute |
| Live driving past race intro camera | **works (`v0.2.1`)** | Race started and finished manually on strict native x86-64; both `0x8c0a89ba` and `0x8c02318c` translated (`8,815` functions), scripted `MODE SELECT -> down -> A` reaches `5.6B` (`polys=3118, tris=17467, bad=0`) |

Windows x64 is the primary tested platform (native D3D11 window, XInput, portable GNU Rust toolchain). Linux x86-64 builds and runs all CLI/verification workflows.

## Roadmap

Tracked live in Beads under epic `pietr-uuew` (label `curvafaro`) and mirrored in [`TODO.md`](TODO.md):

| Target | Milestone | Beads | Scope |
| --- | --- | --- | --- |
| **`v0.1.7`** ✅ | **Live 3D Driving & Attract-Mode AOT Completeness** | `pietr-uuew.11` | Shipped: 2-byte aligned prologue discovery, `MOV #imm` switch bounds, VRAM dirty-page texture cache, on-screen AOT stop report. `0x8c0a89ba` and `0x8c02318c` resolved in `v0.2.0`–`v0.2.1`. |
| **`v0.2.2`** ✅ | **Linux Native X11 Window & Audio** | `pietr-uuew.14` | Shipped zero-dep Linux X11 window (`dlopen("libX11.so.6")`, keyboard→Maple, `F9`, fullscreen) and Linux `pacat`/`aplay` 44.1 kHz stereo audio with pacing & `F9` volume/mute. |
| **`v0.2.1`** ✅ | **Live Audible AICA Audio & `0x8c02318c` fix** | `pietr-uuew.12` | Shipped: fixed ARMv4T `STRH`/`LDRH` (`U=1` + immediate offset) and scaled `load_store` barrel shift (`key_ons=32`, `audible=93,096` FMV / `137,182` `5.6B`), plus `sts.l pr; mova` AOT discovery (`8,815` functions, `5.6B` zero-stop). |
| **`v0.2.5`** | **Advanced GPU Video Filters & D3D11 Optimizations** | `pietr-uuew.13` | Add 16x Anisotropic Filtering, 2x/4x MSAA, FXAA, Lanczos3, CRT/Scanlines & xBRZ shaders in `F9`; move CRI Sofdec YUV422→RGBA decode to a GPU pixel shader; add VRAM dirty-page tracking, `DXGI_SWAP_EFFECT_FLIP_DISCARD` low-latency present, and true 16:9 widescreen FOV without stretch. |
| **`v0.3.0`** | **Linux GPU Acceleration (Vulkan/wgpu) & Multi-Platform QA** | `pietr-uuew.14` | Add hardware GPU & gamepad parity on Linux x86-64 plus clean-PC RecompLauncher Easy Setup validation on Windows and Linux. |
| **`v0.4.0`** | **Modding Support (HD Textures, Physics & VFS)** | `pietr-uuew.10` | Data-driven GD-ROM VFS overrides from `mods/`, hash-based HD texture replacement in the GPU texture cache, car/track/camera/60fps hooks, and mod manager integration in `curvafaro-launcher`, `F9`, and RecompLauncher (`mods: true`). |

## Your copy (required files & checksums)

To launch Curvafaro you need **one single disc image** of **Sega GT (Dreamcast, PAL EU 1.000)** — nothing else (no Dreamcast BIOS dump, no extracted files, no separate audio tracks). The translator extracts and verifies `1ST_READ.BIN` directly from your image.

Both European copies below are supported and have **100% identical SH-4 code** (only the 3-byte PVD FAD constant differs):

| Option | Filename / Format | Revision ID | Disc Size | CRC32 | Disc MD5 | Disc SHA-256 | `1ST_READ.BIN` (1,956,804 B) SHA-256 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **1 (Nero)** | `Sega GT.nrg` | `sega-gt-eu-1.000` | `809,581,636` B | `d362ad72` | `22f80a249b5d7448a6aa1adad3e73780` | `7b4e3c00ffa8109aff7a0ed93b8b7fc328fde38c41d034fb9b0ee76aa2fe175b` | `8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33` |
| **2 (DiscJuggler)** | `Sega GT (Europe)[DCP].cdi` | `sega-gt-eu-1.000-cdi-dcp` | `798,970,711` B | `93455a1d` | *(verify via SHA-256)* | `d0567c868aa506f27d3be3b4adf06822bfa174ccbac430bf55256a948894a6e3` | `f09d576d96e55eb94711de902ef250d01f779a0c62f7fe8b5b0bc8ab15b57d6c` |

**Not required:**
- Dreamcast BIOS (`dc_boot.bin` / `dc_flash.bin`) — replaced by the runtime.
- Manually extracted `1ST_READ.BIN` or assets — read directly from the `.nrg` / `.cdi` image.
- Proprietary NVIDIA DLLs (`sl.interposer.dll` / `nvngx_dlss.dll`) — optional; without them the renderer runs `FSR/RCAS` + `Aniso 16x` + `MSAA`.

**Quick check:**
```powershell
# Verify disc identity and 1ST_READ.BIN SHA-256
.\segagt.exe --verify-disc "path\to\Sega GT.nrg"
# Compute MD5 on Windows PowerShell
Get-FileHash "path\to\Sega GT.nrg" -Algorithm MD5
```
```bash
# Compute MD5 / SHA-256 on Linux
md5sum "Sega GT.nrg"
sha256sum "Sega GT.nrg"
```

> **Note:** USA (`NTSC-U`), Japan (`NTSC-J`), and `.gdi` / `.chd` dumps are **not** currently recognized by `verify.rs` (only the two PAL EU 1.000 hashes listed above).

A plain ISO9660 `.iso` is read by the same dynamic geometry detector (`2048`/`2336`/`2352` bytes/sector) but has not been tested end to end; `.chd` and `.gdi` are not supported yet.

Keep your disc image after setup: Curvafaro reads game assets directly from it at runtime and never copies or distributes game files or BIOS. Any other revision is reported as unrecognised (`--verify-disc` prints the exact SHA-256 of your `1ST_READ.BIN`).

## Quick start (after the first race passes)

These steps are the target flow, not a validated one yet — see *RecompLauncher packaging*.

1. Install RecompLauncher.
2. Install this game from the launcher.
3. Select your own copy when asked.
4. Preparation runs by itself.
5. Press **Play**.

No terminal, no configuration file, no administrator rights.

## Build from source

Rust stable is enough (tested with 1.95). There are no external dependencies.

```
cargo build --release
```

Windows:

```
.\target\release\segagt.exe --verify-disc
.\target\release\segagt.exe --prepare
.\target\release\segagt.exe --screenshot shots\now.png --self-test shots\self-test.json
```

Linux:

```
./target/release/segagt --verify-disc
./target/release/segagt --prepare
./target/release/segagt --screenshot shots/now.png --self-test shots/self-test.json
```

For the fast local test loop (interpreter + PVR2 software rasterizer, ~5s build, no `src/gen/` recompile):

```powershell
cargo test --bin diag
cargo build --bin diag --release
.\target\release\diag.exe --disc "C:\path\to\Sega GT.nrg" --window
```

Keyboard → Dreamcast Maple controls in `--window` (and interactive `segagt`):
- `Enter`: START · `Z`/`Space`: A · `X`/`Backspace`: B · `A`: X · `S`: Y
- Arrow keys: D-pad / steering · `W`/`Right Shift`: right trigger (gas) · `Q`/`Left Shift`: left trigger (brake) · `Esc`: quit

Quick headless frame capture:

```powershell
.\target\release\diag.exe --disc "C:\path\to\Sega GT.nrg" --boot 1200000000 --frame shots\sofdec.png
.\target\release\diag.exe --disc "C:\path\to\Sega GT.nrg" --boot 2000000000 --start-after 1250000000 --frame shots\after-start.png
```

For repeated local native AOT boot tests, use `cargo build --profile boot-test`. It
keeps the release runtime checks, skips optimization, and caches unchanged work.
The executable is in `target/boot-test/`. The first build compiles `src/gen/` and takes longer.
Use the release build for packaging and final validation.

The copy is found through `SEGAGT_DISC`, then in the current folder, then in your home
folder; `--disc <path>` names any file. No path from a developer's machine is built in,
and no game file is ever copied into the project.

### Commands

| Command | What it does |
| --- | --- |
| `--disc <file>` | use that copy of the game |
| `--verify-disc` | list the disc and identify `1ST_READ.BIN` by SHA-256 |
| `--mechanics` | read the game's options, tables and constants off the disc |
| `--prepare [--max N]` | translate the SH-4 code into `src/gen/` (then `cargo build --release`) |
| `--setup` | headless preparation for RecompLauncher: verify the copy, record it under `RECOMPLAUNCHER_DATA`, compile nothing |
| `--window` (`diag` only) | open an interactive Win32 window (960×720) with live keyboard→Maple controls |
| `--boot <N> [--native] [--start \| --start-after M] [--frame f]` | diagnostic boot up to N instructions; optional START press and PNG frame capture |
| `--trace <N> --every M --trace-out f` | regression trace (PC, registers, RAM, frames) |
| `--check-trace f` | compare against a reference from the same copy |
| `--audit-release [dir]` | pre-publication check: allowed files and git history |
| `--screenshot <png>` | draw the live original-boot state / diagnostic panel to a PNG, not an original game frame |
| `--self-test <json>` | boot the original, then drive the practice race with scripted input and measure move / act / HUD from the car state; does not verify the original video |
| `--play` | open the practice race with keyboard driving (arrows, Esc to quit) |
| `--disasm`, `--scan-thunks`, `--diff-test` | SH-4 analysis tools |

`--prepare` needs a Rust toolchain: it writes Rust modules and then tells you to compile
them. That is a developer step, not the player step. `--setup` is the player step and
needs nothing installed.

## RecompLauncher Easy Setup (`v0.2.4`)

Il profilo segue il [RecompLauncher SDK](https://recomplauncher.com/sdk) (`recomplauncher.json`, schema validato).
Scegli una delle due immagini Dreamcast europee verificate:
- **`Sega GT.nrg`** (CRC32 `d362ad72`, SHA-256 `7b4e3c00ffa8109aff7a0ed93b8b7fc328fde38c41d034fb9b0ee76aa2fe175b`, `1ST_READ.BIN` SHA-256 `8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33`), oppure
- **`Sega GT (Europe)[DCP].cdi`** (CRC32 `93455a1d`, SHA-256 `d0567c868aa506f27d3be3b4adf06822bfa174ccbac430bf55256a948894a6e3`, `1ST_READ.BIN` SHA-256 `f09d576d96e55eb94711de902ef250d01f779a0c62f7fe8b5b0bc8ab15b57d6c`).

Il setup **non richiede prerequisiti installati**: se Rust (`cargo`) non è presente sulla macchina,
l'opzione Easy Setup `Install portable Rust toolchain` (`--install-rust`, attiva di default)
scarica automaticamente un toolchain portatile isolato dentro `{data}/toolchain/`
(`x86_64-pc-windows-gnu` su Windows con linker MinGW integrato, nessun Visual Studio Build Tools
e nessun privilegio da amministratore). La traduzione genera 32 crate Rust paralleli
(`gen_crates/part_000..part_031`) con compilazione a freddo in pochi minuti e ricompilazioni
incrementali del runtime in pochi secondi.

Easy Setup mostra cinque fasi effettive: controllo copia, preparazione dei
sorgenti, traduzione, compilazione Rust e verifica dell'eseguibile. Durante
Cargo la barra del lavoro in corso resta indeterminata, senza percentuali o
stime inventate. Ogni 20 secondi la fase di compilazione riporta il tempo
trascorso. Il setup risulta pronto soltanto dopo compilazione, presenza
dell'eseguibile e salvataggio dello stato. In caso di errore consulta il
registro di Easy Setup. I messaggi di fase usano la lingua di processo
(italiano o inglese); per una prova esplicita, imposta `SEGAGT_SETUP_LANG=it`
oppure `SEGAGT_SETUP_LANG=en`.

I file della build rimangono nel `cache/native-build` della cartella dati di
RecompLauncher. Conserva l'immagine originale: il gioco la legge anche dopo
la compilazione. Il pulsante **Play** avvia direttamente il **gioco originale
ricompilato in modalità nativa x86-64** (`segagt --native-window`, zero
interprete, GPU D3D11 + audio `waveOut` su Windows, X11 + `pacat`/`aplay` su
Linux, controlli live e menu `F9`), non una schermata diagnostica né la gara
di pratica. Il
Single Race, 3D Car Select e audio AICA stereo 44.1 kHz sono attivi su Windows
(D3D11 + `waveOut`) e Linux (X11 via `dlopen` + `pacat`/`aplay`) in `v0.2.2`.
CHD, GDI e GPU hardware Vulkan/wgpu su Linux (`v0.3.0`) restano da implementare.

Verifica il manifest con `tools/check-recomplauncher.py --schema <schema-sdk>`
e aggiungi `--zip <archivio>` per verificare il contenuto del pacchetto.

## RecompLauncher packaging

This section describes the planned public-release package; the current Windows
development preview uses the Easy Setup flow above.

The release is built from the official RecompLauncher SDK
(<https://recomplauncher.com/sdk>, guide <https://recomplauncher.com/sdk-files/guide.md>).
**It is not validated yet, and nothing is published before the tests below pass.** A
readable `recomplauncher.json` alone does not make a working release.

What the package is:

- **Portable files only.** Windows x64: a ZIP of the folder
  (`recomp-gt-<version>-Windows-x64.zip`). Linux x64: a tarball of the same folder
  (`recomp-gt-<version>-Linux-x64.tar.gz`) and an AppImage of it. Never an `.msi` or a
  `setup.exe`: the launcher does not run installers.
- **`recomplauncher.json` at the top of the ZIP and at the AppDir root.** It is kept in
  the repo and copied by the packaging script, never re-typed into a release by hand.
- **One program for setup and play.** `prepare` runs `segagt --setup --disc "{input:game}"`;
  `start` runs `segagt --disc "{input:game}"`. The program that runs is the one in the
  package.
- **Nothing to compile on the player's PC.** `--setup` verifies the copy and writes one
  small record; it does not call `cargo`. The player never installs Rust or Cargo. If a
  local translation step is added later, it must keep that property, and `prepare` will
  carry it.
- **Data under `RECOMPLAUNCHER_DATA`.** `{install}/recompdata`, created by the launcher and
  passed as `RECOMPLAUNCHER_DATA`; the cache lives in its `cache/` folder. Nothing is
  written next to the program, because an update replaces those files.
- **No fixed paths, no privileges.** No absolute path from anyone's PC, no writing outside
  `{install}` and `{data}`, no administrator rights.
- **Linux runs unpacked.** The launcher always unpacks the AppImage and runs it from a
  plain folder, so `APPIMAGE` is never set and the AppImage is not mounted in place. The
  program must work from wherever it is unpacked.

Packaging:

```
pwsh tools/package-release.ps1            # Windows x64 zip
bash tools/package-release.sh             # Linux x64 tarball, plus AppImage if appimagetool is present
```

Still to prove before any release, on clean PCs and on both systems:

- [ ] Install from a fresh RecompLauncher with no Rust, no build tools, no git.
- [ ] A wrong disc is refused with a readable reason, and the player can pick again.
- [ ] The second launch reuses the prepared result and does not redo the work.
- [ ] Play starts the game from the package, on Windows and on Linux.
- [ ] The AppImage runs after unpacking, from the folder the launcher uses.
- [ ] `--audit-release` passes on the tagged tree, and the packaging script finds no game
      data in either archive.

Reference implementations, read for their flow only: Soulcalibur / `dreamcomp`
(<https://github.com/danielgomesvieira2000/soulcalibur-recomp>) documents per-revision disc
checks and the start-file hash and keeps the toolchain separate from the player's data;
Lost Odyssey Recomp
(<https://github.com/freefrank/LostOdysseyRecomp/blob/main/recomplauncher.json>) runs the
same executable for preparation and for play on Windows and Linux. No code is copied from
them: they are GPL and this project is GPL-2.0-or-later, so their code can be reused with attribution.
Importing game data is not the same as this project's local translation step, so their
flow is adapted, not assumed.

## Troubleshooting

- **"copia non riconosciuta" / unrecognised copy.** Your `1ST_READ.BIN` hash is not the
  verified one. Check the revision and the dump, and compare with `--verify-disc`.
- **The disc is not found.** Pass `--disc "<file>"`, or set `SEGAGT_DISC`. Under the
  launcher the path is passed for you.
- **`--prepare` says to run cargo.** That is expected: the developer step writes Rust
  modules, then you compile them. Players use `--setup`, which does not compile.
- **Black frame around 200M or 2.0B.** Expected on transitions: `Presented by SEGA®` appears around 350M–700M, `MPEG Sofdec` around 1.2B, and the splash loop exits into a fade-to-black transition near 2.0B. Use `--window` or capture past the transition to inspect subsequent screens.
- **No window or audio on Linux.** Ensure `DISPLAY` is set for the X11 window (`libX11.so.6` loaded via `dlopen`) and `pacat` (PulseAudio/PipeWire) or `aplay` (ALSA) is installed; headless CLI/screenshot runs skip both automatically.

## Limits

- Strict native x86-64 AOT (`segagt --native`, **8,815** translated functions, zero interpreter fallback) runs Single Race start to finish on Windows with live controls, Direct3D 11 rendering (`polys=3118, tris=17467, textures=123, bad=0` at `5.6B`), and live 44.1 kHz AICA stereo audio via WinMM `waveOut` (`key_ons=32, audible=137,182`).
- The practice race (`--play`, `--self-test`) is a declared fallback. Its car uses the
  values the original binary stores (`--mechanics`), but it is not the original code path.
- Two European PAL 1.000 copies are verified (`.nrg` and `Sega GT (Europe)[DCP].cdi`); plain `.iso` is untested; `.chd`/`.gdi` are unsupported.
- Windows uses Direct3D 11 + WinMM `waveOut` + XInput; Linux x86-64 uses the zero-dep runtime X11 window (`dlopen("libX11.so.6")`, CPU software present) and `pacat`/`aplay` audio (`v0.2.2`). Vulkan/wgpu GPU acceleration and gamepad polling on Linux remain planned for `v0.3.0`. Dreamcast VMU saves persist to `{data}/saves/vmu_a1.bin`.
- Clean-PC RecompLauncher QA across both Windows and Linux remains open on the release checklist above.

## Pubblicazione

`RELEASE-ALLOWLIST.txt` è l'elenco **esplicito** dei file pubblicabili. Prima di pubblicare:

1. `segagt --audit-release .` — nessun file fuori elenco, nessun dump, nessun modulo generato.
2. `tools/audit-archive.ps1 <zip>` (o `tools/audit-archive.sh <tar.gz>`) — stesso controllo
   sull'archivio di release.
3. `git log --all --name-only` nel clone di release — nessun file vietato nella storia.

Stato attuale (`v0.2.2`): **preview Windows + Linux X11/audio pronta** (Single Race giocabile con controlli e audio AICA 44.1 kHz live). Restano aperte l'accelerazione GPU Vulkan/wgpu su Linux (`v0.3.0`) e la QA finale su PC pulito.

## Licence

The code in this repository is GPL-2.0-or-later (see `LICENSE`). It contains no SEGA code, assets or
trademarks beyond nominative references; see `NOTICE` and `CREDITS.md`. You need your own
legally obtained copy of the game.

The project moved from MIT to GPL-2.0-or-later on 26 December 2026, so that code from
GPL-2.0 projects (dc-recomp, Flycast) can be reused in the hardware runtime. Releases
published before that date stay under MIT. The original code was written by a single
author (Pietro Capriata) and every commit in this repository is his, so no third-party
consent is needed.
Anyone who distributes this program must offer its corresponding source (GPL-2.0
section 3): this repository at the tagged release is that offer.
