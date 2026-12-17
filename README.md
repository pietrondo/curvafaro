# Curvafaro

<p align="center"><img src="assets/branding/curvafaro.png" alt="Curvafaro: una curva costiera e il fascio di un faro" width="280"></p>

<p align="center">
<a href="https://recomplauncher.com"><picture><source media="(prefers-color-scheme: dark)" srcset="https://recomplauncher.com/assets/press/launcher/badge-light.svg"><img alt="Get it on RecompLauncher" src="https://recomplauncher.com/assets/press/launcher/badge-dark.svg" height="48"></picture></a>
</p>
<p align="center">
<img alt="Windows x64: anteprima" src="https://img.shields.io/badge/Windows-x64%20preview-FBC433?labelColor=152C39">
<img alt="Linux x86-64: solo terminale" src="https://img.shields.io/badge/Linux-x86--64%20CLI-FBC433?labelColor=152C39&logo=linux&logoColor=white">
<a href="LICENSE"><img alt="Licenza MIT" src="https://img.shields.io/badge/license-MIT-FBC433?labelColor=152C39"></a>
<img alt="Serve una copia originale" src="https://img.shields.io/badge/disc-own%20copy-FBC433?labelColor=152C39">
</p>

Progetto non ufficiale per ricompilare *Sega GT* (Dreamcast) in Rust.

Ricompilazione **statica** del programma Dreamcast, non un remake e non un emulatore nel
percorso di gioco: il codice SH‑4 del disco viene tradotto in Rust, compilato in codice
nativo, e un runtime Rust sostituisce l'hardware della console. Dove un indirizzo non è
ancora tradotto, il runtime usa un interprete SH‑4 di riferimento.

Il progetto **non contiene nulla del gioco**: né disco, né asset, né BIOS, né il modulo
tradotto. Il modulo si genera sul computer di chi possiede il gioco, dalla propria copia
verificata, e non va distribuito.

> "Sega GT" e "Dreamcast" sono marchi di SEGA Corporation. Questo progetto non è affiliato
> né approvato da SEGA. Vedi `NOTICE`.

## Stato del boot nativo

**16 dicembre 2026: il gioco originale non è ancora giocabile.** Nell'ultima prova
di sviluppo con la copia PAL (`sega-gt-eu-1.000`), la build Rust nativa ha superato
il precedente arresto a `0x8C0B083E`. Il boot senza fallback all'interprete ha
raggiunto il limite del test a 60.000.002 istruzioni SH-4, con PC a `0x8C19402C`.

Tre richieste DMA raggiungono il Tile Accelerator e accodano sei pacchetti.
Le richieste corrispondono a Flycast per PC, indirizzi, lunghezza e DMAOR.
La quarta richiesta vista in Flycast (PC `0x8C1A41AA`, SAR2 `0xACE0BF20`) non
compare nel budget Rust; non è una richiesta osservata e respinta. Non sono
stati verificati `STARTRENDER`, un fotogramma originale, il menu o una gara.

La prova PAL scrive `SPG_HBLANK_INT=0x03450000`: modo 0, comparatore sulla
riga 0. Il runtime generava HBlank anche su righe non richieste. Sul ramo
`fix/pal-hblank` due regressioni coprono il comparatore e la coincidenza
HBlank/VBlank; `rustc --edition 2021 --test src/dc/mem.rs` passa 7 test.
L'effetto sul boot PAL va ancora verificato: l'errore del timer non è
dimostrato come causa del quarto DMA assente.


I tick video e i test sintetici non contano come fotogrammi del gioco originale.
Il profilo Easy Setup qui sotto è per lo sviluppo; nessuna release giocabile è pubblicata.

**Per chi mantiene il progetto:** aggiornare questo README quando si verifica
un traguardo o cambiano le istruzioni di compilazione e avvio. Prima del push,
controllare che le modifiche e i commit in uscita non contengano dati personali
o materiale derivato dal gioco.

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
