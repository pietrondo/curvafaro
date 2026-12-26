# Prestazioni del runtime: dove va il tempo

## Misure

| Avvio | Istruzioni | Tempo | Istruzioni/s |
|---|---|---|---|
| 12M native, prima della cache | 12.000.000 | interrotto a 15 min, mai finito | non misurato |
| 2M native, dopo la cache | 2.000.000 | 2 s | ~1.000.000/s |
| 3M native, dopo la cache | 3.000.000 | 2 s | ~1.500.000/s |
| 4M native, dopo la cache | 4.000.000 | oltre 5 min | non misurato |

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

## Effetti collaterali da tenere d'occhio

- La cache cresce con gli indirizzi visitati: few thousand entries per il
  gioco, trascurabile rispetto alla RAM da 16 MB.
- `aot_block` memorizza anche i `None`: in modalita' nativa un indirizzo
  senza blocco ferma il runner, quindi la voce negativa non viene riletta.
