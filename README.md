# Sega GT — ricompilazione statica (Rust, Windows e Linux)

Ricompilazione **statica** del programma Dreamcast, non un remake e non un emulatore nel
percorso di gioco: il codice SH‑4 del disco viene tradotto in Rust, compilato in codice
nativo, e un runtime Rust sostituisce l'hardware della console. Dove un indirizzo non è
ancora tradotto, il runtime usa un interprete SH‑4 di riferimento.

Il progetto **non contiene nulla del gioco**: né disco, né asset, né BIOS, né il modulo
tradotto. Il modulo si genera sul computer di chi possiede il gioco, dalla propria copia
verificata, e non va distribuito.

> "Sega GT" e "Dreamcast" sono marchi di SEGA Corporation. Questo progetto non è affiliato
> né approvato da SEGA. Vedi `NOTICE`.

## Stato, con prove

| Passo | Stato | Prova |
|---|---|---|
| Legge la copia del giocatore (`.nrg`, ISO9660) | funziona | `--verify-disc`: `sega-gt-eu-1.000`, 1.956.804 byte |
| Traduce SH‑4 → Rust e compila | funziona | `--prepare`: scoperta statica (`bsr`, `jsr` su letterale, prologo SH‑4), 4000 funzioni in 577 moduli locali; poi `cargo build --release` |
| Esegue il programma ricompilato | parziale | 48.000.000 istruzioni, 23 frame video, 788 accessi hardware non emulati |
| Raggiunge il menu / una gara | **bloccato** | si ferma nell'inizializzazione: mancano PowerVR2, Holly e Maple |
| Audio, comandi, salvataggi | non verificato | dipende dal punto sopra |
| RecompLauncher | non integrato | non c'è ancora una gara da lanciare |

Il punto esatto del blocco è l'hardware della console: senza la GPU (liste di comando,
texture, tile/vertex), i registri Holly (interrupt, DMA, bus G2) e Maple (controller/VMU),
il gioco resta nel suo ciclo di avvio e non disegna nulla. Non è aggirabile con un'immagine
sostitutiva senza smettere di essere una ricompilazione fedele.

## Compilare

Serve Rust stabile (testato con 1.95). Nessuna dipendenza esterna.

Windows (PowerShell):

```
cargo build --release
.\target\release\segagt.exe --verify-disc
.\target\release\segagt.exe --prepare
.\target\release\segagt.exe --screenshot shots\now.png --self-test shots\self-test.json
```

Linux:

```
cargo build --release
./target/release/segagt --verify-disc
./target/release/segagt --prepare
./target/release/segagt --screenshot shots/now.png --self-test shots/self-test.json
```

La copia del gioco si cerca con `SEGAGT_DISC`, nella cartella corrente, o nei percorsi
tipici; `--disc <percorso>` ne indica una qualsiasi. Nessun file del gioco viene copiato nel
progetto: viene letto a runtime.

### Comandi

| Comando | Cosa fa |
|---|---|
| `--disc <file>` | usa quella copia del gioco |
| `--verify-disc` | elenca il disco e identifica `1ST_READ.BIN` con SHA‑256 |
| `--prepare [--max N]` | traduce il codice SH‑4 in `src/gen/` (poi compila con `cargo build --release`) |
| `--boot <N> [--native]` | esegue N istruzioni e stampa lo stato del boot |
| `--trace <N> --every M --trace-out f` | traccia di regressione (PC, registri, RAM, frame) |
| `--check-trace f` | confronta con un riferimento della stessa copia |
| `--audit-release [dir]` | controllo di pubblicazione: elenco file ammessi e storia git |
| `--screenshot <png>` | avvia, disegna ~120 frame, salva il PNG ed esce senza prendere il focus |
| `--self-test <json>` | avvia come un giocatore, misura movimento/azione/HUD, scrive l'esito |
| `--disasm <0xaddr>`, `--scan-thunks`, `--diff-test` | strumenti di analisi del codice SH‑4 |

Su Linux la finestra non è ancora disegnata (backend grafico mancante): tutti gli altri
comandi, `--screenshot` compreso, funzionano. Su Windows la finestra usa solo Win32/GDI e
non prende il focus quando è un controllo automatico.

## Pubblicazione

`RELEASE-ALLOWLIST.txt` è l'elenco **esplicito** dei file pubblicabili. Prima di pubblicare:

1. `segagt --audit-release .` — nessun file fuori elenco, nessun dump, nessun modulo generato.
2. `tools/audit-archive.ps1 <zip>` (o `tools/audit-archive.sh <tar.gz>`) — stesso controllo
   sull'archivio di release.
3. `git log --all --name-only` nel clone di release — nessun file vietato nella storia.

Stato attuale: **pubblicazione bloccata**. Il test di fedeltà (arrivo al menu e a una gara)
non passa, e senza quel test la release non va pubblicata.

## Licenza

Codice originale, licenza MIT (`LICENSE`). Nessuna libreria di terze parti, nessun codice o
asset SEGA.
