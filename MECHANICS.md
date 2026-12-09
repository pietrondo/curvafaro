# Sega GT — numeri e regole

Questa è una **ricompilazione statica**, non un remake: i numeri che contano (fisica delle
vetture, danni, cambi, regole delle gare, comandi, HUD, comportamento degli avversari) sono
dentro il codice SH‑4 di `1ST_READ.BIN`. Il runtime li esegue così come sono; non vengono
reinventati. Questo foglio elenca ciò che è stato verificato e ciò che resta da leggere dal
codice. Un valore marcato **sconosciuto** non è stato stimato: è ancora da estrarre.

## Copia verificata

| Voce | Valore | Fonte |
|---|---|---|
| Revisione disco | `sega-gt-eu-1.000` (PAL) | `--verify-disc` |
| `1ST_READ.BIN` | 1.956.804 byte | `--verify-disc` |
| SHA‑256 del programma | `8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33` | `--verify-disc` |
| Base di caricamento in RAM | `0x8C010000` | `game.rs` (come fa la console) |
| Ingresso del programma | `0x8C140F60` | `main.rs`, seme della traduzione |
| Pila iniziale | `0x8C00F400`, `SR = 0xF0` | `game.rs`, stato di boot del BIOS |
| Copie accettate | solo quella con l'hash sopra | `verify.rs` (`is_known`) |

## Hardware emulato dal runtime

| Voce | Valore | Fonte |
|---|---|---|
| CPU | Hitachi SH‑4, 200 MHz | specifica pubblica Dreamcast |
| RAM principale | 16 MB | specifica pubblica Dreamcast |
| VRAM | 8 MB | specifica pubblica Dreamcast |
| Uscita video | 640×480 | specifica pubblica Dreamcast |
| Audio | 44,1 kHz, 16 bit | specifica pubblica Dreamcast |
| Memoria della ricompilazione | `ram[0x10000 ..]` = programma, `pc = 0x8C010000` | `game.rs` |

## Boot misurato (ultima esecuzione)

| Voce | Valore |
|---|---|
| Istruzioni eseguite | 47.999.998 (120 frame × 400.000) |
| Frame video contati | 23 |
| Accessi hardware non emulati | 788 |
| Chiamate BIOS registrate | 0 |
| PC all'ultimo frame | `0x8C1A6D88` |
| Esito | resta nel ciclo di inizializzazione, nessun menu |

## Cosa manca, in ordine

1. **Holly** — bus G2, interrupt, DMA. Il gioco attende un interrupt o un trasferimento che
   nessuno completa.
2. **PowerVR2** — liste di comando, tile/vertex, texture: senza GPU non esiste immagine.
3. **Maple** — controller e VMU: senza, niente comandi né salvataggi.

Finché questi tre non sono emulati, non c'è una gara da misurare: per questo i valori di
guida qui sotto restano sconosciuti invece di essere inventati.

## Valori di gioco ancora da estrarre

| Voce | Stato | Dove sarà letto |
|---|---|---|
| Velocità massima e rapporti del cambio | sconosciuto | funzioni di fisica della vettura nel codice SH‑4 |
| Accelerazione, frenata, sterzo | sconosciuto | stesse funzioni |
| Danni e usura | sconosciuto | logica di gara |
| Regole delle gare, giri, tempo | sconosciuto | logica di modalità |
| Comandi e mappatura tasti | sconosciuto | lettura Maple + tabelle di input |
| HUD (posizione, giri, velocità) | sconosciuto | codice di disegno PowerVR2 |
| Comportamento degli avversari | sconosciuto | intelligenza artificiale delle vetture |

Nessuno di questi è inventato: in `mechanics.json` sono segnati `estimated` proprio perché
non sono ancora stati estratti dal codice. La ricompilazione deve eseguire i valori originali,
non approssimarli. Verranno scritti qui con l'indirizzo della funzione quando l'hardware
emulato permetterà di raggiungere una gara e leggerli in esecuzione.
