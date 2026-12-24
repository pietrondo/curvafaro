# Sega GT — numeri e regole

Questa è una **ricompilazione statica**, non un remake: il codice SH‑4 di `1ST_READ.BIN`
viene tradotto ed eseguito così com'è, quindi i numeri qui sotto non sono impostati dal
runtime — sono quelli che il programma originale usa. Il comando `segagt --mechanics`
li rilegge dal disco di chi gioca e li stampa con il loro indirizzo: se un valore cambia,
questo foglio è sbagliato.

Indirizzi = indirizzi di gioco (base `0x8C010000`). Le letture in Deep mode (Ghidra 12.1.4,
`SuperH4:LE:32:default`) caricano il file a `0x0`, quindi nel pseudo‑C di Ghidra lo stesso
punto appare come `indirizzo − 0x8C010000`.

## Copia verificata

| Voce | Valore | Fonte |
|---|---|---|
| Revisione disco | `sega-gt-eu-1.000` (PAL) | `--verify-disc` |
| `1ST_READ.BIN` | 1.956.804 byte | `--verify-disc` |
| SHA‑256 del programma | `8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33` | `--verify-disc` |
| Base di caricamento in RAM | `0x8C010000` | `game.rs` |
| Ingresso del programma | `0x8C140F60` | `main.rs` |
| Pila iniziale | `0x8C00F400`, `SR = 0xF0` | `game.rs` |
| Copie accettate | solo quella con l'hash sopra | `verify.rs` (`is_known`) |

## Hardware emulato dal runtime

| Voce | Valore | Fonte |
|---|---|---|
| CPU | Hitachi SH‑4, 200 MHz | specifica pubblica Dreamcast |
| RAM principale / VRAM | 16 MB / 8 MB | specifica pubblica Dreamcast |
| Uscita video / audio | 640×480 / 44,1 kHz 16 bit | specifica pubblica Dreamcast |
| ID PowerVR2 | `0x17FD11DB`, revisione `0x11` | `mem.rs`, riferimento dcrecomp |
| Memoria della ricompilazione | `ram[0x10000 ..]` = programma, `pc = 0x8C010000` | `game.rs` |

## Boot misurato

400.000.000 istruzioni, 199 frame, 1.123 accessi hardware registrati, nessun fault. Il
boot supera il controllo dell'ID PowerVR2 (`0x8C1A6D88`) e le prime letture del disco;
l'ultimo blocco storico era il vettore di sistema `0x8C0000E0` (riavvio al menu), chiamato
con r4=1, r5=-5 dopo le richieste GD-ROM. Il runtime ora risponde a quel vettore e il gioco
prosegue.

Letture del disco eseguite dal codice originale (comando GD-ROM `0x11`, settori da 2048 byte):

| FAD | LBA | Cosa ha letto | Fonte |
|---|---|---|---|
| `0x32185` (205.189) | 205.039 | descrittore di volume ISO9660 | log `--boot`, `GDROM READ ok` |
| `0x3218C` (205.196) | 205.046 | directory radice | log `--boot`, `GDROM READ ok` |

Dopo le letture il gioco entra nel suo ciclo di task a `0x8C183700` (tabella di funzioni a
`0x8C5D714C`, flag a `0x8C5D7258`) e resta lì: non emette più accessi hardware e non
disegna. Mancano PowerVR2 (liste TA, texture, framebuffer), Maple (controller, VMU) e gli
interrupt Holly (VBlank, render done), quindi il menu e la gara non possono ancora essere
mostrati né giocati. La vecchia gara ricostruita non è più il percorso principale.

## Opzioni del menu

Record da `0x15C` byte: nome[16] (NUL), `u32` tipo (`4`), `u32` puntatore al valore in RAM,
`u32` numero di scelte, poi una scelta da 20 byte (etichetta[16] + `u32` valore). Con 0
scelte l'opzione è numerica e la prima entrata contiene il massimo. Inizializzate da
**`0x8C010CBE`** (`FUN_00000cbe`, pseudo‑C pulito): azzera il blocco opzioni, poi
`0x8C010CE6 mov #2,r3` → `0x8C010CE8 mov.l @(0x38,pc),r1 = 0x8C2546CC` → `mov.l r3,@r1`,
cioè **TOTAL LAPS = 2**.

| Indirizzo | Opzione | Scelte / massimo | Predefinito |
|---|---|---|---|
| `0x8C0DAF18` | RACE TYPE | 16: `00(SINGLE) 01(TIME) 02(DUAL) 03(QUALIFY) 04(CH_POINT) 05(CH_TRIAL) 06(CH_DRIVER_T) 07(CH_400-1000) 08(CH_MAXSPEED) 09(CH_TIME) 10(CH_WSKWORKS) 11(CH_TAIKYU) 12(PRACTICE) 13(DEMO01) 14(DEMO02) 15(WATCH)` | 0 = SINGLE |
| `0x8C0DB074` | COURSE | numerica, massimo 40 | 0 |
| `0x8C0DB1D0` | TOTAL LAPS | numerica, massimo 100 | 2 |
| `0x8C0DB32C` | CAR ENTRY | 6: `1 2 3 4 5 6` | — |
| `0x8C0DB488` | CAR0 PLACE | 6: `POSITION 1..6` = 0..5 | — |
| `0x8C0DB5E4` | RACE PAD1 | 8: `TYPE A` … `TYPE H` | — |
| `0x8C0DB740` | VIEW TYPE | 3: `Driver's View` `Tatuno's View` `OutSide  View` | — |
| `0x8C0DB89C` | PLAYER 1 AT&MT | 2: `AT` `MT` | — |
| `0x8C0DB9F8` | CD TRACK | 12: `GT SNOWBO BAD BLACK LEAVE MAIN IN REMEMBER SCREAM SMOOTH SPEED RACE1 SYSTEM SELECT` | `0xFFFFFFFF` = nessuno |
| `0x8C0DBB54` | COLLISION MAP | `DISP OFF` `DISP ON` | — |
| `0x8C0DBCB0` | ENV TYPE | `REAL MODE` `GAUDY MODE` `GAUDY2 MODE` | — |
| `0x8C0DBE0C` / `0x8C0DBF68` | DEBUG MODE / DEBUG PRINT | ON/OFF | — |
| `0x8C0DC0C4` | Delay Player No | 2: `PLAYER 1P` `PLAYER 2P` | — |
| `0x8C0DC220` | Delay Time(Sec) | 10: `0 Sec` … `9 Sec` = 0, 30, 60 … 270 s | — |
| `0x8C0DC37C` | Ragu Time | 10: `0 Sec` … `9 Sec` = 0, 30, 60 … 270 s | — |

La griglia è di **6 vetture**: `CAR ENTRY` arriva a 6, `CAR0 PLACE` ha 6 posizioni e
l'inizializzazione `0x8C010CBE` riempie 6 slot (ciclo `for (i = 0; i < 6; i++)`, in
`FUN_00000cbe`). Il nome `Tatuno's View` è nel programma (`0x8C0DB770`), non è un errore
di lettura: la vista interna si chiama così.

## Fisica (funzioni lette in Deep mode)

| Funzione | Cosa fa | Valori |
|---|---|---|
| **`0x8C02DEC8`** (`FUN_0001dec8`) | resistenza aerodinamica | `v² · 0.125 · k`, con `0.125` a `0x8C02DF70`, `k = 1.1` di serie (`0x8C02E03C`) o `1.35` col kit (`0x8C02DF88`). Il campo `+0x34` della struttura vettura (`0x180` byte, base `0x8C2CA4C4`) **seleziona il kit**, non è l'area frontale; la velocità arriva da `+0x38`/`+0x3C` e l'area per vettura non è ancora stata estratta. Il `0.125` coincide con `rho/g` (1,225/9,8), ma è un'interpretazione, non una costante dichiarata |
| **`0x8C02EE58`** (`FUN_0001ee58`) | forza del pneumatico | la limita al carico della ruota (confronto con 1.0 normalizzato), quindi la decelerazione massima è `mu·g`, non una costante |
| **`0x8C030434`** (`FUN_00020434`) | aderenza del pneumatico | `mu` dalla tabella superfici `0x8C0DD040`, corretta da sensibilità al carico `0x8C0DCDC0` e curva di carico `0x8C0DCD40` |

Il **solo modello di pratica** applica anche un limite semplificato alla velocità d'imbardata: `|yaw rate| ≤ μ·g / velocità`, usando `μ = 1.2` su asfalto e `g = 9.81 m/s²`. È un limite fisico derivato dall'aderenza per evitare che la vettura giri oltre la presa disponibile; è una stima del modello di pratica, non una formula verificata nel codice originale.
| `0x8C0338F8` (pool) | attrito contro i muri | tabella `0x8C0DD118` |
| `0x8C034930` (call site) | velocità di sterzata | `r4` dalla pool `0x8C034974` = tabella `0x8C0DCCC8`; `0x8C034934 JSR @R3` al callee `0x8C02D0B4` dalla pool `0x8C034970`; `r5=10`, `r6=50` caricati subito prima |

Tabelle (float a 4 byte, valori esatti):

| Indirizzo | N | Valori |
|---|---|---|
| `0x8C0DD040` superfici | 12 | 0.80 0.85 0.90 0.80 0.90 **1.20** · 0.63 0.68 0.72 0.63 0.72 0.80 |
| `0x8C0DCDC0` sensibilità al carico | 11 | 1.20 1.20 1.20 1.10 1.00 0.95 0.90 0.85 0.80 0.80 0.80 |
| `0x8C0DCD40` curva di carico | 21 | 0.85 1.00 1.10 1.00 0.90 0.87 0.84 0.82 0.81 0.80 0.80 0.79 0.79 0.78 0.77 0.76 0.75 0.74 0.73 0.70 0.65 |
| `0x8C0DD118` muri | 10 | 0.40 0.20 0.12 0.10 0.09 0.08 0.07 0.06 0.05 0.04 |
| `0x8C0DCCC8` sterzata | 11 | **4.0** 4.6 5.2 5.8 6.4 7.0 7.6 8.0 8.4 8.8 9.2 |
| `0x8C0307DC` asfalto | 1 | 1.20 (mu) |

Altre costanti aero: deriva laterale `1.5` (`0x8C02E040`), centro di pressione Z `−2.73 m`
(`0x8C02E048`), `0.95` (`0x8C02DF68`).

## Vettura e cambio (Deep mode, Ghidra 12.1.4)

Funzioni lette con `native_function_pseudocode` (Ghidra, `SuperH4:LE:32:default`,
indirizzi di gioco):

| Funzione | Cosa fa | Cosa contiene |
|---|---|---|
| **`0x8C02C11E`** | init della vettura | `MOV.L @(0x26,PC),R2` → pool `0x8C02C1B8` = `0x8C0DD3B0`; a `0x8C02C124` `JSR @R3` a `0x8C0CAF14`, routine di copia a blocchi (`memcpy`: sotto `0x41` byte passa a una jump table, sopra copia 8 byte per volta) chiamata con sorgente il blocco e destinazione il record da `0x180` byte a `0x8C2CA4C4` (pool `0x8C02C1D4`) |
| **`0x8C0CAF14`** | copia a blocchi | non è specifico della vettura: è il `memcpy` usato dall'init per portare le specifiche nel record runtime che la fisica legge a `+0x34`, `+0x38`, `+0x3C` |
| **`0x8C086764`** | stampa in debug i parametri | coppie formato/valore per `MaxPower`, `MaxTrque`, `gear 1..7`, `gear f` (stringhe a `0x8C0DFCA8`…`0x8C0DFD1C`) |
| **`0x8C086A3A`** | stampa la curva di coppia | 24 bande (`0x18`) da **9 float** ciascuna, accumulate: `somma += coefficiente[i] * banda[i]`, poi `"trq %5d: %f"` (`0x8C0DFDE4`) |
| **`0x8C02EE58`** | forza del pneumatico | limita la forza al carico della ruota (ciclo sulle 4 ruote, `0x54` byte per ruota) |
| **`0x8C030434`** | aderenza | indicizza la tabella superfici e le due tabelle di carico; base del record vettura da pool `0x8C0304B0` = `0x8C2CA4C4` |

### Blocco specifiche a `0x8C0DD3B0`

Float a 4 byte, offset dal blocco. Le dimensioni sono coerenti con le etichette del
debug (`LENGTH`, `WIDTH`, `HEIGHT`, `WHEELBASE`, `WEIGHT`); gli altri campi sono
riportati con il loro offset perché il nome non è ancora dimostrato.

| Offset | Valore | Nota |
|---|---|---|
| `+0x00` | `1360.0` | peso, kg (coerente con `WEIGHT`) |
| `+0x04` | `4.28` | lunghezza, m |
| `+0x08` | `1.76` | larghezza, m |
| `+0x0C` | `1.23` | altezza, m |
| `+0x10` | `2.425` | passo, m |
| `+0x14` / `+0x18` | `1.46` / `1.46` | ripartizione dei pesi (ant./post.), da confermare |
| `+0x1C`…`+0x24` | `0.135` ×3 | |
| `+0x28` / `+0x2C` / `+0x30` | `0.40` / `0.496` / `0.65` | |
| `+0x34` / `+0x38` / `+0x3C` | `0.0` / `1.83` / `0.32` | |
| `+0x40` / `+0x44` | `0.40` / `0.40` | |
| `+0x48` / `+0x4C` | `0.32165` / `0.3179` | |
| `+0x50` | `1308.0` | campo stampato accanto a `MaxPower`; unità non dimostrata |
| `+0x54` / `+0x58` / `+0x5C` / `+0x60` | `10000` / `8500` / `9500` / `700` | giri: limite, zona rossa, massimi, minimo (ipotesi coerente con i nomi del debug) |
| `+0x64` | `6.0` | numero di marce |
| `+0x68` | `4.3` | rapporto finale |
| `+0x6C` | `3.288` | retromarcia |
| `+0x70` | `1.0` | campo non nominato |
| `+0x74`…`+0x84` | `3.483` `2.015` `1.391` `1.000` `0.762` | rapporti 1ª…5ª |
| `+0x88` / `+0x8C` | `0.0` / `0.0` | 6ª e 7ª vuote: il cambio usa 5 rapporti su 6 slot |
| `+0x90`…`+0xA8` | `7750/0`, `7750/4200`, `7750/4800`, `7750/5200`, `7750/5800`, `7750/6200`, `0/6800` | coppie di giri usate dal cambio |

La curva di coppia non è nel programma: `0x8C086A3A` la legge da un puntatore
passato dal chiamante (dati vettura) e la valuta su 24 bande da 9 coefficienti.
I valori per vettura stanno quindi nei dati del disco, non in `1ST_READ.BIN`, e
il foglio non li inventa.

### Sterzata: cosa è verificato e cosa manca

Il call site è verificato sul binario: a `0x8C034930` `MOV.L @(0x10,PC),R4` carica il
puntatore `0x8C0DCCC8` dalla pool `0x8C034974`; a `0x8C034932` `MOV.L @(0x0F,PC),R3`
carica `0x8C02D0B4` dalla pool `0x8C034970`; a `0x8C034934` `JSR @R3` chiama il callee,
con `r5=10` e `r6=50` impostati immediatamente prima. `--mechanics` rilegge e stampa
questi due puntatori.

Il callee è stato letto in Deep mode (`0x8C02D0B4`, pseudo‑C Ghidra): limita l'indice a
`param3 = 10` (la tabella ha 11 entrate) e interpola linearmente tra `tabella[i]` e
`tabella[i+1]` con i due convertitori `0x8C0CAB94` e `0x8C0CACF0`; la scala è `1000`
(word `0x8C02D0FA`, float `0x8C02D0FC`). L'aritmetica esatta (il divisore costruito da
`param4`) resta da confermare con misure a più velocità in Flycast: il clamp e
l'interpolazione però non sono più un'ipotesi.

## Cosa resta da leggere

Danni e usura, punteggi delle Championship, intelligenza degli avversari, disegno
dell'HUD e mappatura dei tasti non sono ancora letti: restano `estimated` in
`mechanics.json` e verranno aggiunti qui con l'indirizzo della funzione quando
saranno letti. Il cambio e la curva di coppia invece sono ora documentati sopra
(blocco `0x8C0DD3B0` e routine `0x8C086A3A`), e `--mechanics` li rilegge dal disco:
la regola di cambiata e i rapporti non sono più una stima. Il runtime esegue
comunque il codice originale, quindi questi numeri servono a documentarlo, non a
farlo funzionare.

## Come si controlla

```
segagt --mechanics      # stampa opzioni, tabelle e costanti lette dal disco
```

Ogni riga ha l'indirizzo da cui viene: se il disco è quello con l'hash sopra, i valori
stampati devono coincidere con le tabelle di questo foglio.

