# Tool e progetti esterni per portare avanti Curvafaro

Ricognizione del 2026-12-25 su toolchain, progetti di ricompilazione Dreamcast
e strumenti di reverse engineering usabili da Curvafaro (Sega GT recomp).

Tutto quanto segue è stato letto direttamente nelle fonti indicate; dove la
fonte non è stata verificata in originale la voce è marcata come *da
verificare*.

## 1. Strumenti che ci mancano davvero

| Tool | A cosa serve | Stato |
|---|---|---|
| Toolchain SH-4 (GCC cross) + CMake | ricompilare il gioco in codice nativo per l'host | da installare: è il prerequisite della GUI |
| Ghidra + processor `SuperH4` (base `0x8C010000`) | analisi statica del programma del disco | opzionale, alto valore |
| Flycast come GDB server | debug del guest passo-passo con simboli | opzionale |
| `kodachi` (reshaped) | carving del programma: function starts, literal pool, switch table | opzionale, acceleratore |
| `gditools3`, GD-ROM Explorer, InHex | ispezione del disco e del GD-ROM | opzionale |

Nota: il disco del gioco contiene 1ST_READ.BIN (il programma caricato a
`0x8C010000`); `kodachi carve -o build/game 1ST_READ.BIN` produce `map.txt`
(function starts, literal pool, switch table) e `refs.txt`. Il nostro
approccio AOT fa la stessa cosa a runtime, ma la mappa statica aiuta a
nominare le funzioni.

## 2. Progetti di recomp Dreamcast analizzati

### dc-recomp (bwalsh321)
Il riferimento più maturo per il workflow "portare un gioco DC".
- `tools/bringup.sh` produce un `REPORT.md` e un `config.toml` per gioco.
- Dichiarazione esplicita dei loop di attesa (`spin_wait`, `idle_wait`): è
  esattamente il nostro punto di stallo attuale.
- Validazione forte: *l'interprete è il riferimento*, i due run (interprete e
  AOT) devono produrre log byte-identici (`cmp frames.log events.log
  mmio.log`). Noi facciamo la stessa cosa con `--diff-test`, ma confrontiamo
  registri e non log strutturati: è un'estensione che vale la pena fare.
- Strumenti di probing: `--random-input`, `--watch-mem`, `--peek`, `--poke`,
  save states.Utile il `--random-input` per scuotere i rami non coperti.
- Build con `-DDC_CHECK_MODES`; variabile d'ambiente `DCRECOMP_DISC` per
  l'immagine disco.

### dcrecomp (sp00nznet)
- Script Python molto utili: `tools/sh4_disasm.py`, `static_recompile.py`,
  `generate_stubs.py`, `extract_gdi.py`.
- Tabella esplicita delle feature hardware: supportate delay slot, Store
  Queue, TA, PVR DMA; AICA è solo stub. Utilissima per capire cosa ci
  aspetta dopo la GPU.

### dream-recomp (phobos665)
- Copertura dichiarata 78.9% con stampa delle regioni non decodificate: è il
  modo migliore per misurare i nostri progressi (abbiamo un equivalente in
  `--diff-test`, ma non ancora una percentuale).
- `DREAM_DEV_INTERPRETER=ON` come fallback: il nostro `--native` / interprete
  funziona già in questo modo.
- `docs/emitter-design.md`: regole di folding dei literal pool (solo se
  read-only), RTS come `return` vs non-local return, `jsr @r1` con
  `c.pr = pc + 4`. Sono dettagli di emitter che dovremo rispettare quando
  estenderemo la traduzione AOT.
- Config TOML per gioco: da adottare, è l'aggancio naturale per la GUI.

### outtrigger-recomp (8bitplusUK)
Il modello più vicino alla GUI che Pietro ha in mente: un installer che
verifica i tool mancanti, scarica le librerie con SHA-256 fisso e lascia un
log per passo (`install-logs\`). È il riferimento per il flusso
"scegli CD → scarica tool → ricompila".

### MetropolisStreetRacer (Qilin1066)
- Identificazione del disco tramite hash del programma, con build
  "sperimentali" per le altre regioni.
- Vulkan 1.3 e upscale da 1× a 8×: utile per la finestra della GUI.

### sonic-adventure (reshaped)
Decompilazione *byte-matching* con build su PC (SDL3 + Vulkan): il traguardo
estremo della famiglia recomp, e la prova che la strada è praticabile.

## 3. Tool di reverse engineering

- `AltoRetrato/Dreamcast-Disassembly-Debugging-and-Decompilation-Diaries`:
  Ghidra con processor `SuperH4` e base `0x8C010000`; tool `dc-re-ghidra`
  che assegna nomi ai registri SH4/MMIO, marca i dati read-only come
  costanti e risolve i simboli SDK via crc32; Flycast come GDB server.
- `iamsh4/dc-re-ghidra`: script Ghidra + `sdk-symbols.txt`.
- `Kochise/dreamcast-docs` e `gditools3` / GD-ROM Explorer / InHex per il
  lato disco.

## 3b. Fonti tecniche da usare come riferimento

- **KallistiOS, documentazione del driver GD-ROM**
  <https://kos-docs.dreamcast.wiki/group__gdrom__syscalls.html>: la tabella dei
  comandi del BIOS (`cd_cmd_code_t`) e le strutture dei parametri. Da lì si
  ricava che `0x11` = DMAREAD (FAD, conteggio, destinazione), `0x18` = INIT,
  `0x28` = GET_VERS. E' la fonte che ha smentito l'ipotesi "0x28 = lettura
  di settori".
- **Riferimento hardware Dreamcast**
  <https://www.portthepast.com/reforge/research/dreamcast/>: mappa dei registri
  PVR2 (`0xA05F8000`+), SPG (`0x005F809C` SPG_STATUS, `0xA05F80CC`
  SPG_VBLANK_INT, `0xA05F80D4` SPG_LOAD), AICA (`0x00700000`), DMA e
  interrupt.
- **Mappa registri Sega 1999** "Dreamcast/Dev.Box System Architecture"
  <https://segaretro.org/images/7/78/DreamcastDevBoxSystemArchitecture.pdf>:
  il blocco System Bus (SB_ISTNRM a `0x005F6900`, maschere IML, Maple, GD-ROM,
  DMA).

## 4. Mappa registri: la correzione che cambia il debugging

La mappa registri autorevole è **"Dreamcast/Dev.Box System Architecture"**
(Sega, 1999), oggi leggibile su SegaRetro:
<https://segaretro.org/images/7/78/DreamcastDevBoxSystemArchitecture.pdf>

Da lì (System Bus block):

- `0x005F6900` SB_ISTNRM (interrupt normali), `0x005F6904` SB_ISTEXT,
  `0x005F6908` SB_ISTERR
- `0x005F6910/6914/6918` IML2NRM/EXT/ERR, `0x005F6920..` IML4\*,
  `0x005F6930..` IML6\*

Conseguenza pratica: **`0xA05F810C` non è SB_ISTNRM**. Quel indirizzo
appartiene al blocco PVR2/SPG ed è il registro contatore **SPG_STOPWATCH**
(0xA05F8100 SPG_STATUS, 0xA05F8104 SPG_INTCTL, 0xA05F8108 SPG_INT_MODE).
Il nostro runtime lo stava rispondendo con il valore di riga video, cosa
che non può mai azzerare i 10 bit bassi: il guest aspetta che il
contatore Wrappi e il boot si ferma lì.

## 4b. La leva per far avanzare il boot: il polling del video

Il guest di Sega GT aspetta il cambio di riga interrogando in polling
`SYNC_STAT`/`SPG_STATUS`: su hardware brucia un frame intero di cicli per
ogni attesa, e da li' il boot consumava ~4 milioni di istruzioni per frame
(il 90% del budget di 120M era attesa, non lavoro).

La soluzione e' quella che `dc-recomp` chiama `idle_wait`/`spin_wait`:
quando il guest interroga lo stesso registro a distanza di poche
istruzioni, si avanza il clock video di una riga per lettura invece di far
bruciare istruzioni. La sequenza di righe vista dal guest resta identica
(e gli interrupt video si alzano al momento giusto), ma il
conteggio istruzioni non si trascina piu'.

## 5. Gap di Curvafaro (cosa fare con questi materiali)

1. **SPG_STOPWATCH/SPG_STATUS**: implementare il contatore reale (è il
   blocco che oggi ferma il boot).
2. **Confronto interprete vs AOT strutturato**: passare da "66 funzioni
   confrontate" a un confronto di log (registri, MMIO, video) come in
   dc-recomp, con una percentuale di copertura.
3. **Mappa statica delle funzioni**: integrare `kodachi` (o il nostro
   equivalente) per nominare le funzioni del programma: oggi i nomi sono
   solo indirizzi.
4. **Toolchain + installer**: la GUI esiste già (integrazione
   RecompLauncher: `recomplauncher.json` -> `segagt.exe --launcher-prepare
   --disc=...`, 5 passi in `src/launcher.rs`: Verify, Stage, Translate,
   Compile, Finalize) ma **non scarica i tool**: chiede Cargo stabile e il
   linker Windows già installati e poi compila con `cargo build --release
   --locked --offline`. Il passo mancante è l'acquisto automatico della
   toolchain, con SHA-256 fisso e log per passo (pattern outtrigger-recomp).
5. **Config TOML per gioco**: percorso, hash, regione, parametri SPG — da
   cui derivare la pagina del gioco su recomp.fyi.
5b. **Polling del video**: applicato (vedi 4b): il clock video avanza di una
   riga per lettura in polling, cosi' il budget di istruzioni misura lavoro
   e non attesa.
6. **Registrazione del toolchain**: su <https://recomp.fyi/toolchains> non
   esiste ancora una riga "recompilers" per Dreamcast; Curvafaro potrebbe
   essere il primo toolchain Dreamcast registrato. Sega GT è l'unico gioco
   Dreamcast presente su <https://recomp.fyi/games/dreamcast> (35 giochi
   Dreamcast, 74 progetti).

## 6. Decisioni prese da questi materiali

- La GUI (scelta CD → download tool → ricompilazione) esiste già per i
  passi 1, 3 e 4 (verifica della copia, traduzione AOT, compilazione Rust) e
  resta da aggiungere il passo 2, il download della toolchain, following
  outtrigger-recomp: verifica dei tool mancanti, download con SHA-256, log
  per passo, nessuna scrittura fuori dalla directory del progetto.
- L'interpretatore resta il riferimento: la regola "i due run devono essere
  equivalenti" vale come in dc-recomp, e il `--diff-test` è lo strumento che
  ce lo garantisce.
- Il prossimo ostacolo tecnico è hardware, non AOT: il boot si blocca in un
  loop di attesa su un registro PVR2/SPG.