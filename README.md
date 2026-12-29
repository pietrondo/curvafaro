# Curvafaro

<p align="center"><img src="assets/branding/curvafaro.png" alt="Curvafaro: una curva costiera e il fascio di un faro" width="280"></p>

<p align="center">
<a href="https://recomplauncher.com"><picture><source media="(prefers-color-scheme: dark)" srcset="https://recomplauncher.com/assets/press/launcher/badge-light.svg"><img alt="Get it on RecompLauncher" src="https://recomplauncher.com/assets/press/launcher/badge-dark.svg" height="48"></picture></a>
</p>
<p align="center">
<img alt="Windows x64: anteprima" src="https://img.shields.io/badge/Windows-x64%20preview-FBC433?labelColor=152C39">
<img alt="Linux x86-64: solo terminale" src="https://img.shields.io/badge/Linux-x86--64%20CLI-FBC433?labelColor=152C39&logo=linux&logoColor=white">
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

## Status: Strict Native x86-64 AOT reaches `MODE SELECT`, 3D Car Select & 3D `DEEP ROCK ROAD` Race Track (`v0.1.2`)

![Playability roadmap](assets/playable-preview-status.svg)

Strict native x86-64 AOT (`segagt --native`, **zero interpreter fallback**) now executes
**10,500,000,109 guest SH-4 instructions** (**2,120,433,464 translated native x86-64 blocks**)
continuously with VMU saves active (`vmu_r=90`, `AICA key_ons=10`, `bad=0`), rendering:

- **2.2B instructions (`--native`)**: authentic **Sega GT Title Screen** (`461,995,274` native blocks, `render=319`, `bad=0`)
- **3.2B instructions (`--native`)**: authentic **`MODE SELECT` Main Menu** with VMU Memory Card enabled (`682,422,617` native blocks, `render=444`, `polys=184`, `tris=366`, `bad=0`)
- **5.6B instructions (`--native`)**: authentic **3D `PEUGEOT 206 XS` Car Select** with floor reflection (`1,134,149,551` native blocks, `render=692`, `polys=173`, `tris=2133`, `textures=17`, `bad=0`)
- **10.5B instructions (`--native`)**: authentic **3D `DEEP ROCK ROAD` Race Track** (`2,120,433,464` native blocks, `render=1266`, `polys=1311`, `sprites=6`, `tris=7158`, `textures=71`, `bad=0`)

Paired with the zero-dependency **Direct3D 11 hardware GPU 3D renderer & upscalers** (`1x`–`4K`,
FSR/RCAS, NIS Sharpen, Bicubic, Bilinear, Nearest, dynamic DLSS Streamline probe) and the
interactive **`F9` in-game settings overlay** + XInput gamepad support. Live driving controls/HUD
verification past the race intro camera and host AICA audio output remain the next milestones.

![Curvafaro: 6.504 Routine Rust in tabella, 113.014 Indirizzi SH-4 unici in tabella, 1.255 Trasferimenti DMA al TA](assets/progress.svg)

**The interpreter-driven `diag` path boots the original game, navigates via Maple controller
input through `MODE SELECT` → `SINGLE RACE` → `CLASS SELECT` → `CAR SELECT` → `COURSE SELECT` →
`RACE SESSION`, and renders authentic 640×480 3D Sega GT gameplay scenes on `DEEP ROCK ROAD`
(`tris=7023, textures=71, bad=0`). The strict native AOT executable has not reached the menu or
a playable race yet.**
With SH-4 FPU `0x__FD` decode/execution fixes (`FTRV`, `FSCHG`, `FRCHG`, `FPCHG`, `FIPR`),
PVR2 TA 32B/64B header framing and empty-EOL fixes, SH-4 Store Queues (`QACR0`/`QACR1` + `PREF`),
Area 3 RAM mirroring, ARM7 FIQ banking/writeback fixes, `GDCC_GETTOC2` (`0x13`) from the NRG TOC,
32/64-bit VRAM interleaving, and the software PVR2 TA rasterizer in place, the optimized
interpreter `diag` build advances cleanly through the real Dreamcast boot, menu, and 3D race load:

- **350M–700M instructions**: `Presented by SEGA®` (640×480, `frame=178`, `render=77`, `polys=9`, `tris=16`, `textures=2`, `bad=0`)
- **1.2B instructions**: `MPEG Sofdec Copyright © 1998 CRI` (640×480, `frame=303`, `render=140`, `polys=8`, `tris=12`, `textures=4`, `SQ=4610`, `bad=0`)
- **2.2B instructions (`--start-after 1700000000`)**: authentic **Sega GT Title Screen (`PRESS START BUTTON`)** (640×480, `frame=553`, `render=337`, `polys=54`, `tris=104`, `textures=8`, `bad=0`)
- **2.7B instructions (+ `--start-after 2230000000 --start-after 2350000000`)**: **`NEW GAME / CONTINUE`** selector (640×480, `frame=678`, `render=399`, `polys=47`, `tris=90`, `textures=7`, `bad=0`)
- **3.2B instructions (+ `--start-after 2500000000`)**: **`MODE SELECT` Main Menu** (640×480, `frame=803`, `render=462`, `SQ=88997`, `TA dma=1255 pkgs=88544`, `polys=184`, `tris=366`, `textures=3`, `bad=0`)
- **5.6B instructions (`--press` into `SINGLE RACE` → `EASY` → `PEUGEOT 206 XS`)**: authentic **3D Peugeot 206 XS Car Preview** with floor reflection (640×480, `render=701`, `polys=174`, `tris=2207`, `textures=17`, `bad=0`)
- **6.1B–9.2B instructions**: **`COURSE SELECT`** & **`RACE SESSION` (`QUALIFY / TRANSMISSION: AT / TYPE: GRIP`)** with rotating 3D **`DEEP ROCK ROAD`** diorama (`render=1106`, `polys=295`, `tris=2251`, `textures=6`, `bad=0`)
- **9.5B–10.5B instructions (`+ 8.2B:a` confirming `GRIP`)**: authentic **3D `DEEP ROCK ROAD` Race Track** (sunset canyons, buildings, asphalt, `DAIHATSU`/`Eurosport`/`McDonald's`/`Bridgestone`/`Ford Racing`/`Pioneer`/`STi`/`Nissan` trackside structures; `render=1268`, `polys=1311`, `sprites=6`, `tris=7023`, `culled=756`, `textures=71`, `bad=0`, `GDROM reads=111 sectors=9135`)

These title and menu observations are from interpreter `diag`; strict native AOT now renders the
authentic 640×480 splash screens with zero interpreter fallback:

- **700M instructions (`--native`)**: `Presented by SEGA®` (640×480, `frame=178`, `render=81`, `154,933,131` translated blocks, `SQ=2785`, `TA dma=246 pkgs=3232`, `polys=10`, `tris=18`, `textures=2`, `bad=0`)
- **1.2B instructions (`--native`)**: `MPEG Sofdec Copyright © 1998 CRI` (640×480, `frame=303`, `render=144`, `265,755,339` translated blocks, `SQ=4730`, `TA dma=435 pkgs=5570`, `polys=8`, `tris=12`, `textures=4`, `bad=0`)
- **1.345B stop (`--native`)**: stopped at `1,345,791,371` guest steps (`298,370,146` translated blocks, `frame=340`, `render=162`) on untranslated CRI thunk `0x8c1b8398`; all 16 contiguous sibling stubs (`0x8c1b831c–0x8c1b842a`) are staged in `functions.extra` for the next `--prepare`/build pass. AICA key-ons are still 0; native title/menu, race controls, and gameplay remain unverified.

| Step | State | Evidence |
| --- | --- | --- |
| Reads your copy (`.nrg`, `.cdi`, ISO9660) | works | `--verify-disc`: `sega-gt-eu-1.000` (`.nrg`, `8a6f6340...`) and `sega-gt-eu-1.000-cdi-dcp` (`Sega GT (Europe)[DCP].cdi`, `f09d576d...`), both 1,956,804 bytes |
| Prepares SH-4 code (bounded) | works | `--prepare --max 20000`: 6,905 functions discovered in 324 local modules with O(1) P1 dispatch |
| Runs the recompiled program | partial | Interpreter `diag` reaches **`MODE SELECT`** at 3.2B; strict native AOT (`--native`) executes **1.345B** instructions (`298.3M` translated blocks), renders `Presented by SEGA®` (700M) and `MPEG Sofdec` (1.2B) in 640×480, and stops at CRI thunk `0x8c1b8398` (siblings staged in `functions.extra`, rebuild pending) |
| Reads the disc & FlashROM | works | GD-ROM `0x11` DMAREAD (`MAX_READ_SECTORS=8192`), `0x10` PIOREAD, `0x13` GETTOC2 (NRG v1/v2 `DAOI`/`ETNF`), `0x28` GET_VERSION (`status[2]` byte count); EU 5-partition FlashROM returning `0` on read success |
| PVR2 / TA renderer (GPU D3D11 + CPU fallback) | works (3D + upscaling) | Zero-dep Direct3D 11 hardware 3D renderer (`src/gpu/d3d11.rs`, `1x`–`4K`, FSR/RCAS, NIS, Bicubic, Bilinear, Nearest, dynamic DLSS probe → FSR fallback) + CPU software fallback; renders `Presented by SEGA®`, `MPEG Sofdec`, `PRESS START BUTTON`, `NEW GAME / CONTINUE`, `MODE SELECT`, **3D `PEUGEOT 206 XS`** (`tris=2207`), **3D `DEEP ROCK ROAD` diorama** (`tris=2251`), and **3D `DEEP ROCK ROAD` in-race track** (`polys=1311, tris=7023, textures=71, bad=0`) |
| In-game `F9` settings & XInput gamepad | works | Interactive 4-tab `F9` overlay (`GRAPHICS`, `AUDIO`, `CONTROLS`, `GENERAL`) in both `segagt --native-window` and `diag --window`, borderless fullscreen, dynamic `xinput1_4.dll` controller polling, live GPU/FPS/VMU HUD, persisted to `{data}/game-settings.toml` |
| ARM7 / AICA & G2 DMA | partial | ARM7TDMI interpreter with fixed FIQ banking/LDM writeback (`pietr-sg93`), AICA timers/RTC, handshake `0x00812418 = 0x1e`, G2 DMA RAM↔AICA/VRAM with per-channel IRQs; host audio output unverified |
| Controller (Maple bus) | works (menus & race entry) | active-low controller reply verified in Shinobi `PDS_PERIPHERAL[0]` and Sega GT `GetPad(0)`; navigates FMV skip → `PRESS START BUTTON` → `NEW GAME` → `MODE SELECT` → `SINGLE RACE` → `EASY` → `206 XS` → `DEEP ROCK ROAD` → `QUALIFY / AT / GRIP`; live Win32 keyboard→Maple mapping wired in `diag --window` and `segagt` |
| Desktop launcher & RecompLauncher SDK | partial | `crates/curvafaro-launcher` (`eframe` GUI + CLI `prepare`/`play`/`verify`) and schema-validated `recomplauncher.json` (`start.opens = "game"`) |
| Reaches Main Menu (original binary via interpreter `diag`) | **works** | authentic 640×480 `MODE SELECT` rendered at 3.2B (`render=462, polys=184, tris=366, bad=0`); native AOT has not reached it |
| Reaches a 3D race (original binary via interpreter `diag`) | **works (intro/track)** | authentic 640×480 3D **`DEEP ROCK ROAD`** track rendered at 9.5B–10.5B (`render=1268, polys=1311, tris=7023, textures=71, bad=0`); driving input/HUD verification, native AOT race, and GPU hardware rendering (`pietr-uuew.9`) remain open |
| Playable race (practice, declared fallback) | works | `--play` drives a native car built from the original's values (`--mechanics`); `--self-test` runs it headless with scripted input |
| VMU saves (`{data}/saves/vmu_a1.bin`) | works | 128 KB Dreamcast VMU on Maple Port A slot 1 (formatted 200-free-block FAT, `GET_MEDIA_INFO`/`BLOCK_READ`/`BLOCK_WRITE`/`GET_LAST_ERROR`, atomic disk persistence) |
| Host audio | unverified | ARM7/AICA registers and timers active; host audio output pending |

Unit tests: `cargo test --bin diag` passes **198/198** (0 failures); `cargo test --bin segagt` (bootstrap) passes **220/220** (0 failures); `cargo test --manifest-path crates/curvafaro-launcher/Cargo.toml --locked` passes **3/3** (0 failures).

Windows is the tested platform. On Linux every command runs (including `--screenshot`),
but there is no window yet.

**Cosa manca al rilascio**

1. Navigare da `MODE SELECT` (`Single race` / `Time attack`) alla scelta auto/pista e renderizzare/guidare la prima gara 3D originale.
2. Continuare il boot AOT nativo da `0x8c16d074`, chiudere i target non tradotti e verificare una schermata autentica di gara prima di dichiarare la preview giocabile.
3. Verificare grafica 3D, audio host AICA, comandi, progressione, salvataggi VMU e installazione pulita RecompLauncher su Windows e Linux.

Una data di rilascio non è ancora stimabile: il gioco raggiunge il menu principale `MODE SELECT`, ora l'obiettivo è la prima gara 3D.

**Riferimenti tecnici per il prossimo ciclo**

- [CAB2 `tools/discover.py`](https://github.com/Thiago86/CAB2/blob/main/tools/discover.py) automatizza il ciclo build → boot → raccolta del target di codice sconosciuto → aggiornamento della tabella → nuovo build. Adattare il metodo al nostro runner AOT per fermarsi sul primo target ignoto e conservarne PC, caller e contesto; non copiare il tool, che è legato a CAB2.
- [dreamcomp architecture](https://github.com/danielgomesvieira2000/dreamcomp/blob/main/docs/ARCHITECTURE.md) separa translator, runtime hardware, renderer/audio, frontend e port layer e descrive run deterministiche con report e screenshot. Per Curvafaro la lezione pratica è tenere separati progresso del guest, pacchetti TA consumati e frame presentato, confrontando il checkpoint AOT con il trace Flycast già acquisito.
- [Blue Stinger Recompiled su RecompLauncher](https://recomplauncher.com/game/bluestingerrecomp) documenta un percorso con Vulkan, fallback software, impostazioni in gioco e validazione contro Flycast. Sono riferimenti per la fase successiva: prima dimostrare geometria 3D corretta nel percorso software, poi valutare accelerazione grafica e opzioni; una GPU non può correggere TA che non produce triangoli.

Il prossimo checkpoint tecnico è quindi `0x8c16d074`: classificare il target come funzione AOT mancante o istruzione non supportata, correggerlo e ripetere un boot limitato. Accettare il checkpoint grafico solo quando il percorso nativo presenta primitive 3D valide e confrontabili con Flycast; in seguito misurare texture, audio e controlli separatamente.

## Your copy

Two verified European copies of **Sega GT (Dreamcast, PAL EU 1.000)** are supported (both have 100% identical SH-4 code; only the 3-byte PVD FAD constant differs):

1. **Option 1 — `Sega GT.nrg` (`sega-gt-eu-1.000`, Nero image)**:
   - Disc size: `809,581,636` bytes · CRC32: `d362ad72`
   - Disc SHA-256: `7b4e3c00ffa8109aff7a0ed93b8b7fc328fde38c41d034fb9b0ee76aa2fe175b`
   - `1ST_READ.BIN`: `1,956,804` bytes · SHA-256: `8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33`
2. **Option 2 — `Sega GT (Europe)[DCP].cdi` (`sega-gt-eu-1.000-cdi-dcp`, DiscJuggler image)**:
   - Disc size: `798,970,711` bytes · CRC32: `93455a1d`
   - Disc SHA-256: `d0567c868aa506f27d3be3b4adf06822bfa174ccbac430bf55256a948894a6e3`
   - `1ST_READ.BIN`: `1,956,804` bytes · SHA-256: `f09d576d96e55eb94711de902ef250d01f779a0c62f7fe8b5b0bc8ab15b57d6c`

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

## RecompLauncher Easy Setup (anteprima Windows 0.1.0)

Il profilo segue il [RecompLauncher SDK](https://recomplauncher.com/sdk) (`recomplauncher.json`, schema validato).
Per la prova locale su Windows x64, prepara uno ZIP portatile da un checkout
senza moduli di gioco generati, usando `tools/package-recomplauncher.ps1 -Out dist\curvafaro-0.1.0-windows-x64.zip`.
Estrai lo ZIP, poi in RecompLauncher usa **Developer tools → Add a build**
sulla cartella estratta (oppure installa la release direttamente da RecompLauncher).
Scegli una delle due immagini Dreamcast europee verificate:
- **`Sega GT.nrg`** (CRC32 `d362ad72`, SHA-256 `7b4e3c00ffa8109aff7a0ed93b8b7fc328fde38c41d034fb9b0ee76aa2fe175b`, `1ST_READ.BIN` SHA-256 `8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33`), oppure
- **`Sega GT (Europe)[DCP].cdi`** (CRC32 `93455a1d`, SHA-256 `d0567c868aa506f27d3be3b4adf06822bfa174ccbac430bf55256a948894a6e3`, `1ST_READ.BIN` SHA-256 `f09d576d96e55eb94711de902ef250d01f779a0c62f7fe8b5b0bc8ab15b57d6c`).

Il setup verifica `1ST_READ.BIN`, traduce e compila con il toolchain Rust
stabile già installato, incluso il linker Windows. Non installa Rust
automaticamente e non richiede privilegi da amministratore.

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
la compilazione. Il pulsante Play di questo profilo apre **la diagnostica
del codice originale in modalità nativa**, non la gara di pratica. Il
menu e la prima gara non sono ancora verificati. CHD, GDI e una finestra
Linux restano da implementare e non sono pubblicizzati come supportati.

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
- **No window on Linux.** Known: the Linux backend draws offscreen only; the other
  commands work and `--screenshot` writes the frame.

## Limits

- The interpreter-driven original binary reaches the authentic `MODE SELECT` menu at 3.2B instructions. The strict native AOT path reaches **1.345B** instructions (rendering `Presented by SEGA®` and `MPEG Sofdec` in 640×480) before stopping at `0x8c1b8398`; native title/menu and 3D race are not yet reached.
- GPU acceleration and original 3D gameplay are not verified.
- The practice race (`--play`, `--self-test`) is a declared fallback. Its car uses the
  values the original binary stores (`--mechanics`), but it is not the original code path.
- Two European PAL 1.000 copies are verified (`.nrg` and `Sega GT (Europe)[DCP].cdi`); plain `.iso` is untested; `.chd`/`.gdi` are unsupported.
- Host audio output is not implemented or not verified yet; Dreamcast VMU saves persist to `{data}/saves/vmu_a1.bin`.
- The launcher integration is prepared but unproven until the checklist above passes.

## Pubblicazione

`RELEASE-ALLOWLIST.txt` è l'elenco **esplicito** dei file pubblicabili. Prima di pubblicare:

1. `segagt --audit-release .` — nessun file fuori elenco, nessun dump, nessun modulo generato.
2. `tools/audit-archive.ps1 <zip>` (o `tools/audit-archive.sh <tar.gz>`) — stesso controllo
   sull'archivio di release.
3. `git log --all --name-only` nel clone di release — nessun file vietato nella storia.

Stato attuale: **pubblicazione bloccata**. Il test di fedeltà (arrivo al menu e a una gara)
non passa, e senza quel test la release non va pubblicata.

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
