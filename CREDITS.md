# Credits

This build uses none of the original game's own files.

The user's own Sega GT disc image is read locally at setup/runtime via `--disc`; it is never copied into this repository or distributed in any release archive. No SEGA assets, BIOS, or ROM/disc dumps are included.

## Author & License

- **Curvafaro** by Pietro Capriata — <https://github.com/pietrondo/curvafaro> (licensed under `GPL-2.0-or-later`).

## GPL-2.0 Upstream References & Acknowledgments

The Dreamcast hardware runtime derives register semantics and architectural references from these GPL-2.0 open-source projects:

- **Flycast** (<https://github.com/flyinghead/flycast>) — SH-4 Store Queues (`QACR0`/`QACR1`, `PREF`), Area 3 RAM mirroring, SH-4 TMU timers (`TMU0`/`1`/`2`), Holly/G2 DMA interface (`SB_ADSTAG`/`SB_ADSTAR`/`SB_ADLEN`), `STARTRENDER`/`RENDER_DONE` IRQ semantics (`SB_ISTNRM` bits 0/1/2), AICA register map, timers, interrupts, ARM7 address space, GD-ROM `0x28` (`GDCC_GET_VERSION`) HLE, PVR2 YUV420→YUV422 converter, and Maple 128 KB VMU flash protocol (`core/hw/sh4/`, `core/hw/aica/`, `core/hw/arm7/`, `core/hw/holly/`, `core/hw/pvr/`, `core/hw/maple/`, `core/reios/gdrom_hle.cpp`).
- **Sega GT Recompilation Project / dc-recomp** (<https://github.com/bwalsh321/dc-recomp>) — ARM7TDMI interpreter (`src/arm7/arm7.cpp`), CPSR/FIQ/ARMRST semantics, AICA 64-channel timing (`KYONEX`, `MSLC`, `LP`/`EG`, `CA`, `SCILV`, `src/aica/aica.cpp`), GD-ROM BIOS HLE (`src/machine/bios.cpp`), 32/64-bit VRAM interleaving (`include/dcrecomp/pvr/pvr.h`), framebuffer readback (`src/pvr/fb.cpp`), and PVR2 TA scene & software rasterizer design (`src/pvr/scene.cpp`, `src/pvr/render.cpp`).
- **dcrecomp** (<https://github.com/sp00nznet/dcrecomp>) — 32/64-byte PVR2 Tile Accelerator packet parsing reference (`src/hal/pvr2_ta.c`).
- **dream-recomp** (<https://github.com/phobos665/dream-recomp>) — PVR2/TA, HLE, and AICA runtime documentation (`docs/runtime-pvr.md`, `docs/runtime-hle.md`, `docs/runtime-aica.md`).
- **RecompLauncher** (<https://github.com/elripalda/RecompLauncher>) — Easy Setup packaging standard and launcher integration schema (`recomplauncher.json`).

Source files containing derived logic carry SPDX headers and explicit upstream attribution. No SEGA code or assets are included. "Sega GT" and "Dreamcast" are trademarks of SEGA Corporation; this project is not affiliated with or endorsed by SEGA.
