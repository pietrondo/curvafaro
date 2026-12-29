# Prestazioni del runtime: dove va il tempo

## Misure

| Avvio | Istruzioni | Tempo | Istruzioni/s |
|---|---|---|---|
| 12M native, prima della cache | 12.000.000 | interrotto a 15 min, mai finito | non misurato |
| 2M native, dopo la cache | 2.000.000 | 2 s | ~1.000.000/s |
| 3M native, dopo la cache | 3.000.000 | 2 s | ~1.500.000/s |
| 4M native, dopo la cache | 4.000.000 | oltre 5 min | non misurato |
| 60M interprete, dopo il fix del clock | 60.000.000 | 15 s | ~4.000.000/s |

La fase lenta comincia fra 3M e 4M istruzioni ed e' comune all'interprete:
non e' nel codice tradotto, ma nel percorso di emulazione condiviso.

## Causa trovata

Il dispatcher esegue un blocco AOT per volta e, per ogni blocco, cerca il
codice da eseguire con `gen::lookup(addr)`. Quel `lookup` e' generato come
una catena di 2856 moduli (`src/gen/part_*.rs`), ognuno con un `match` sugli
indirizzi: i blocchi di una stessa funzione sono sparsi fra tutti i moduli,
quindi la ricerca e' lineare e mediamente lunga.

Cio' costava piu' del codice emulato: ~13.000 istruzioni al secondo, mentre
un emulatore SH-4 in Rust normale ne fa milioni.

Il dispatcher chiedeva inoltre `std::env::var_os("SEGAGT_IRQ_PROBE")` a ogni
blocco: una lettura dell'ambiente che allocava e confrontava stringhe.

## Correzioni

1. **Cache dei blocchi AOT** (`Cpu::aot_cache`): la mappa degli indirizzi e'
   gia' nota e non cambia, quindi basta ricordare la risposta per ogni
   indirizzo visitato. La cache e' nel `Cpu`, condivisa fra il dispatcher e
   le chiamate AOT.
2. **Variabile d'ambiente letta una volta** all'inizio di `run_mode`.

## Il blocco al primo vertical blank

Il rallentamento non era un rallentamento: era un blocco. Il guest si fermava
al primo vertical blank (circa 3.999.967 istruzioni) e non avanzava piu'.

La causa era nel clock video (`Video::tick`): la griglia delle righe
(`lines * steps_per_line`) era piu' corta del frame (`steps_per_frame`),
perche' `steps_per_line = steps_per_frame / lines` troncava il resto della
divisione. Superata la fine della griglia, il ciclo che avanza le righe
ripartiva dal primo frame e non poteva mai raggiungere la fine: un ciclo
infinito dentro `tick_video`, cioe' dentro ogni singola istruzione.

La soglia misurata (3,998M veloce, 3,99999M bloccato) coincide con la fine
della griglia (3.999.967 step), e il thread di guardia del binario
diagnostico indicava la fase "clock video" con il PC fermo.

Correzione: il frame dura esattamente quante righe
(`steps_per_frame = steps_per_line * lines`), come sull'hardware reale, dove
il periodo del frame e' il periodo di riga per il numero di righe. Il test
`il_frame_copre_tutte_le_righe` copre l'invariante.

Dopo la correzione il boot prosegue: 60M di istruzioni in 15 s, primo frame
del PVR2 presentato a 640x480, DMA della TA attivo, Maple che risponde.

## Effetti collaterali da tenere d'occhio

- La cache cresce con gli indirizzi visitati: few thousand entries per il
  gioco, trascurabile rispetto alla RAM da 16 MB.
- `aot_block` memorizza anche i `None`: in modalita' nativa un indirizzo
  senza blocco ferma il runner, quindi la voce negativa non viene riletta.

## Ottimizzazioni native x86-64 AOT (`v0.1.5`, 2026-12-30)

| Revisione | Benchmark (`--boot 1500000000 --native`) | Tempo | Throughput SH-4 |
|---|---|---|---|
| `v0.1.4` (baseline) | 1.500.000.000 istruzioni (378 frame) | `51s–59s` | ~25–29M/s |
| `v0.1.5` Wave 1 (RAM/tick inline + block coalescing) | 1.500.000.000 istruzioni (378 frame) | `22.69s` | ~66M/s |
| `v0.1.5` Wave 2 (intra-fn loops + `run_native_fast` + `-O3` runtime) | 1.500.000.000 istruzioni (378 frame) | **`8.88s`** | **~169M/s (`6.2×`)** |

Principali interventi applicati:
1. **Loop intra-funzione AOT (`src/sh4/emit.rs`)**: i branch interni a una funzione restano nel `loop { match cpu.pc { ... } }` con `budget = 128` e uscita immediata su `cpu.mem.irq_pending()`, dimezzando le uscite verso il dispatcher (`327M → 162M`).
2. **Coalescing di `cpu.steps` e `tick_video(N)` per blocco base**: una sola chiamata inline a `tick_video(N)` per blocco invece di 1,5 miliardi di chiamate cross-crate per istruzione.
3. **Fast-path `#[inline(always)]` su bus RAM/AICA e `tmu_interrupt()` (`src/dc/mem.rs`)**: eliminati ~1 miliardo di lookup `BTreeMap` su `IPRA` quando nessun canale TMU ha `UNF|UNIE`, e accesso diretto alla RAM prima dei controlli MMIO.
4. **Dispatcher nativo diretto `run_native_fast` (`src/game.rs`, `src/gen.rs`)**: indicizzazione diretta della slice `gen::p1_table()` senza `HashMap`/`OnceLock`, rimozione di `aot_cache`, batching dell'ARM7 ogni 256 istruzioni SH-4 e singola fetch `arm7_read32` per istruzione ARM7.
5. **Profilo `-O3` su `segagt-core` e `segagt-recomp` (`src/launcher.rs`)** + cache dell'overlay ARGB (`src/settings.rs`, `src/gpu/d3d11.rs`) e skip del decode framebuffer CPU quando la scena GPU D3D11 è attiva.
