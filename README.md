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

## Status: the original binary runs, but its picture and input are not there yet

![Curvafaro: 3.995 Routine Rust in tabella, 49.000 Indirizzi SH-4 unici in tabella, 6 Trasferimenti DMA al TA](assets/progress.svg)

**The original game does not reach its menu or a race yet.** The latest verified strict native
boot runs a 120M-instruction ceiling with no AOT-missing stop. The channel-2 TA handler is now
boot-verified: the guest's transfer is dispatched to the tile accelerator (6 transfers, 12
queued 32-byte packets) and the guest writes STARTRENDER, the render trigger Flycast also
records. No authentic framebuffer, menu, or Start response has been verified yet. The run now
waits on data the runtime does not deliver: the guest's sector reads (GD-ROM command `0x11`,
DMAREAD) are served for the PVD and the root directory, while the version query it issues next
(command `0x28`, GET_VERS in the KallistiOS command table) has no payload in the runtime; the
guest ends up polling the `0xA05F7000` register page.

| Step | State | Evidence |
| --- | --- | --- |
| Reads your copy (`.nrg`, ISO9660) | works | `--verify-disc`: `sega-gt-eu-1.000`, 1,956,804 bytes |
| Translates SH-4 to Rust | works | `--prepare --max 6500`: 6,504 discovered functions in 4,415 local modules; bounded BRAF tables and hash-bound callback entries are represented |
| Runs the recompiled program | partial | Strict PAL boot runs a 120M instruction ceiling to the end (120,000,001 total) at PC 0x8C1B1BE8; the channel-2 TA transfer is dispatched (6 transfers, 12 queued packets) and STARTRENDER is written; no presented frame verified |
| Reads the disc from the original code | partial | GD-ROM command `0x11`: PVD at FAD `0x32185` and root directory at `0x3218C` read into RAM; command `0x28` (sector read) is refused, so the guest spins on the drive registers (952,542 reads of `0xA05F7000` in the 120M run) |
| Controller (Maple bus) | partial | register-level Maple DMA and a standard controller reply are implemented; the original sets the bus up but never starts a transfer, so no input reaches it yet |
| Reaches the menu / a race (original binary) | **blocked** | 120M-instruction strict boot completes its budget without a menu or verified original framebuffer; the guest is waiting for GD-ROM data that the runtime does not deliver |
| Playable race (practice, declared fallback) | works | `--play` drives a native car built from the original's values (`--mechanics`); `--self-test` runs it headless with scripted input |
| Audio, saves | unverified | depends on the steps above |

The program runs the original `1ST_READ.BIN`; the window shows the live state of that
binary (instructions, PC, video frame, disc reads, BIOS calls) with a clear note that the
original menu and race cannot be shown yet. There is no Godot remake. The practice race is
a declared fallback for the core loop: it is not the original code path, and it is the only
thing the start-up does not run.

Latest strict native checkpoint (PAL EU, boot file SHA-256
`8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33`): the isolated `boot-test`
build ran strict `--native --hw` with a 120,000,000-instruction ceiling and completed the budget
at 120,000,001 instructions, PC `0x8C1B1BE8`, PR `0x8C1945BE`, SR `0x400000F0`, with no
AOT-missing stop. The channel-2 TA handler is boot-verified: 6 transfers, 12 queued 32-byte
packets, and the guest writes STARTRENDER (`0xFFFFFFFF`) at `0xA05F8014`, the render trigger
Flycast also records. No presented frame is verified: a STARTRENDER write is not a rendered
frame, and presentation is still not tracked.

Two AOT discovery defects were fixed to get here, both with regression tests in
`src/sh4/discover.rs`. The first dropped every pending literal target after a call, although
the SH-4 ABI keeps R8-R14 callee-saved; the second classified only part of the opcode set, so
an immediate compare such as `CMP/EQ #imm` discarded the pending target as well. With both
fixed, the runtime render callback at `0x8C1942EC` -- reached through a literal in R11 across a
compare and a branch -- is translated.

The next blocker is the GD-ROM: command `0x28` (sector read) is refused -- the BIOS log
shows `GDROM_SEND_COMMAND id=2 codice=0x28 parametri=0x8c00f354` followed by `GDROM 0x28 payload
unsupported; destination left untouched` -- so the guest polls the GD-ROM registers
(`0xA05F7000`, 952,542 reads) and a second GD-ROM window (`0xA05F6000`, 252,480 reads) waiting
for data that never arrives. Build output and traces stay local and are not part of this
repository.
Windows is the tested platform. On Linux every command runs (including `--screenshot`),
but there is no window yet.

**Cosa manca al rilascio**

1. Presentare il primo fotogramma originale e rendere utilizzabile il menu.
2. Completare una gara e verificare grafica, audio e comandi rispetto all'originale.
3. Verificare la progressione, i salvataggi e l'installazione da zero su Windows e Linux.

Una data di rilascio non è ancora stimabile: il boot non ha raggiunto il menu.

## Your copy

One copy is verified so far:

- Revision `sega-gt-eu-1.000` (European release, 1.0).
- `1ST_READ.BIN`: 1,956,804 bytes,
  SHA-256 `8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33`.
- Format tested: `.nrg`. A plain ISO9660 `.iso` is read by the same code but has not been
  tested end to end; other formats are not read.

Any other revision is reported as unrecognised. It may still load, but no trace, no
translation and no verified badge are claimed for it. `--verify-disc` prints the identity
of the copy you have.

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

For repeated local native boot tests, use `cargo build --profile boot-test`. It
keeps the release runtime checks, skips optimization, and caches unchanged work.
The executable is in `target/boot-test/`. The first build can still take time.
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
| `--boot <N> [--native]` | diagnostic boot up to N instructions: TA counters and render request, without presenting video |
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

## RecompLauncher Easy Setup (anteprima Windows)

Il profilo segue il [RecompLauncher SDK](https://recomplauncher.com/sdk).
Per la prova locale su Windows x64, prepara uno ZIP portatile da un checkout
senza moduli di gioco generati, usando `tools/package-recomplauncher.ps1 -Out <nuovo-zip>`.
Estrai lo ZIP, poi in RecompLauncher usa **Developer tools → Add a build**
sulla cartella estratta. Scegli la tua immagine Dreamcast europea `.nrg`.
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
- **No original frame yet.** The latest strict boot ran a 120M-instruction ceiling without an
  AOT-missing stop, dispatched the channel-2 TA transfer and recorded the guest's STARTRENDER
  write. PowerVR2 rendering and end-to-end controller input remain unverified, and the guest is
  still waiting for GD-ROM data the runtime does not deliver.
- **No window on Linux.** Known: the Linux backend draws offscreen only; the other
  commands work and `--screenshot` writes the frame.

## Limits

- The original binary does not reach its menu or a race yet. PVR output and end-to-end
  controller input are not verified; the latest strict boot is budget-limited and ends waiting
  for GD-ROM data. The program is a work in progress, not yet a playable game.
- The practice race (`--play`, `--self-test`) is a declared fallback. Its car uses the
  values the original binary stores (`--mechanics`), but it is not the original code path.
- One revision is verified; `.iso` is untested; all other disc formats are unsupported.
- Audio and saves are not implemented or not verified.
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
