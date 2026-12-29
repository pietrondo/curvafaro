# Crediti

This build uses none of the original game's own files.

Il disco del gioco resta dell'utente: viene letto a runtime con `--disc`, non viene
copiato nel progetto e non fa parte della release. Nessun asset, BIOS o dump è incluso.

## Riferimenti GPL-2.0

Il runtime dell'hardware deriva da questi progetti, entrambi GPL-2.0:

- Sega GT Recompilation Project (`bwalsh321/dc-recomp`) — interprete ARM7 (`src/arm7/arm7.cpp`),
  semantica dei campi CPSR in MRS/MSR, vettore del FIQ e indirizzo di ritorno, semantica di
  ARMRST, registri AICA e temporizzazione dei 64 canali (`KYONEX`, `MSLC`, `LP`/`EG`, `CA`,
  `SCILV`, `src/aica/aica.cpp`).
- Flycast (`flyinghead/flycast`) — mappa dei registri AICA, semantica di timer, interrupt e
  DMA interno, layout dei registri, spazio di indirizzamento dell'ARM7 e mappa dell'area 0
  (`core/hw/aica/aica.h`, `core/hw/aica/aica.cpp`, `core/hw/aica/aica_mem.cpp`,
  `core/hw/arm7/arm_mem.h`, `core/hw/arm7/arm_mem.cpp`, `core/hw/holly/sb_mem.cpp`).
- Flycast (`flyinghead/flycast`) — registri dell'interfaccia G2 e semantica del DMA SH-4 verso
  l'AICA: avvio del trasferimento, sospensione, fine del trasferimento e interrupt relativo
  (`core/hw/aica/aica_if.cpp`, `core/hw/holly/sb.h`).
- Flycast (`flyinghead/flycast`) — semantica di `STARTRENDER` / `RENDER_DONE` (bit 0/1/2 di
  `SB_ISTNRM`) e comando GD-ROM `0x28` (`GDCC_GET_VERSION`)
  (`core/hw/pvr/pvr_regs.cpp`, `core/hw/pvr/spg.cpp`, `core/hw/holly/holly_intc.h`,
  `core/reios/gdrom_hle.cpp`).
- `bwalsh321/dc-recomp` — HLE BIOS GD-ROM (`src/machine/bios.cpp`, conteggio byte in `status[2]`),
  interleaving VRAM 32/64 bit (`include/dcrecomp/pvr/pvr.h`), lettura framebuffer (`src/pvr/fb.cpp`)
  e parser/rasterizer software PVR2 (`src/pvr/scene.cpp`, `src/pvr/render.cpp`).
- Flycast (`flyinghead/flycast`) — Store Queue SH-4 (`QACR0`/`QACR1`, `PREF`), mirror RAM Area 3,
  timer SH-4 TMU0/1/2, convertitore PVR2 YUV420→YUV422 e protocollo Maple VMU (`128 KB` flash)
  (`core/hw/sh4/storeq.cpp`, `core/hw/sh4/modules/ccn.cpp`, `core/hw/mem/addrspace.cpp`,
  `core/hw/sh4/modules/tmu.cpp`, `core/hw/pvr/pvr_mem.cpp`, `core/hw/pvr/pvr_regs.h`,
  `core/hw/maple/maple_if.cpp`, `core/hw/maple/maple_devs.cpp`, `core/hw/maple/maple_devs.h`).
- `phobos665/dream-recomp` — documentazione e convenzioni PVR2/TA/HLE (`docs/runtime-pvr.md`,
  `docs/runtime-hle.md`, `docs/runtime-aica.md`).
- `sp00nznet/dcrecomp` — riferimento per parser dei pacchetti TA da 32/64 byte
  (`src/hal/pvr2_ta.c`).

I file con codice derivato portano l'intestazione SPDX e l'attribuzione del progetto di
origine. Nessun codice di SEGA è incluso.
