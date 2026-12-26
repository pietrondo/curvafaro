# Crediti

This build uses none of the original game's own files.

Il disco del gioco resta dell'utente: viene letto a runtime con `--disc`, non viene
copiato nel progetto e non fa parte della release. Nessun asset, BIOS o dump è incluso.

## Riferimenti GPL-2.0

Il runtime dell'hardware deriva da questi progetti, entrambi GPL-2.0:

- Sega GT Recompilation Project (`bwalsh321/dc-recomp`) — interprete ARM7 (`src/arm7/arm7.cpp`),
  semantica dei campi CPSR in MRS/MSR, vettore del FIQ e indirizzo di ritorno, semantica di
  ARMRST, registri AICA (`src/aica/aica.cpp`).
- Flycast (`flyinghead/flycast`) — mappa dei registri AICA, semantica di timer, interrupt e
  DMA interno, layout dei registri, spazio di indirizzamento dell'ARM7 e mappa dell'area 0
  (`core/hw/aica/aica.h`, `core/hw/aica/aica.cpp`, `core/hw/aica/aica_mem.cpp`,
  `core/hw/arm7/arm_mem.h`, `core/hw/arm7/arm_mem.cpp`, `core/hw/holly/sb_mem.cpp`).

I file con codice derivato portano l'intestazione SPDX e l'attribuzione del progetto di
origine. Nessun codice di SEGA è incluso.
