# Motore grafico: presentare il frame originale (3D e 2D)

Piano per il renderer PVR2 di Curvafaro, con i punti già verificati
sulle fonti e quelli ancora da mettere a terra.

## 1. Cosa c'e' gia' nel runtime

- **VRAM**: 8 MB in `Memory.vram`, finestra 32 bit sequenziale
  (`0xA5000000`) gia' mappata. Manca la finestra 64 bit interleaved
  (`0xA4000000`) usata per le texture.
- **Coda TA**: `Memory.ta_fifo` raccoglie i pacchetti da 32 byte che il
  guest scrive col DMA canale 2 (`ta_dma`, `ta_packets`).
- **Registri PVR2**: `Memory.regs` con 0xA05F8xxx (FB_DISPLAY_*, FB_RENDER_*,
  FB_CLIP_*, TA_INIT, ecc.); `start_render_write` segnala la scrittura di
  STARTRENDER (`0xA05F8014`).
- **Uscita**: `canvas.rs` (bitmap GDI per la finestra) e `png.rs` (salvataggio
  di un framebuffer 0x00RRGGBB). `view.rs` oggi disegna solo il pannello di
  stato.

## 2. La pipeline reale

Il guest non disegna triangoli: spinge parametri nella TA, che li assembla in
un flusso di comandi; l'ISP ordina e clippа, genera triangoli; il TSP
campiona le texture e applica blending/fog; il risultato va nel framebuffer
in VRAM; il blocco display lo legge e lo manda allo schermo.

Riferimento: `bwalsh321/dc-recomp` (docs/DESIGN.md sezione 9):
- "TA front end: parse the vertex/polygon parameter stream (opaque,
  punch-through, translucent, modifier-volume lists) into a host-side scene
  description when the game kicks a render (STARTRENDER)".
- "Renderer: draw that scene ... Opaque and punch-through draw with depth
  (PVR2 uses 1/w depth)".
- "Textures: decode the PVR2 formats (twiddled, VQ-compressed, palette 4/8bpp,
  ARGB1555 / RGB565 / ARGB4444, YUV422, stride) on upload".
- "Video out: the final framebuffer comes from our render target, not the
  game's 640x480 framebuffer, except for 2D framebuffer-only scenes (FMV,
  some menus), which are upscaled".

## 3. Due vie, due milestone

**2D (display)**: il guest scrive direttamente nel framebuffer in VRAM
(registri FB_DISPLAY_ADDR1/2, FB_DISPLAY_SIZE, FB_DISPLAY_CFG) e il blocco
display lo copia a schermo. Non serve rasterizzare nulla: basta leggere la
VRAM. E' la via che dà il primo frame.

**3D (ISP/TSP)**: il guest manda i pacchetti TA, la ISP rasterizza i
poligoni nel framebuffer di render (FB_RENDER_ADDR1/2, FB_RENDER_MODULO,
FB_CLIP_X/Y) e poi vale la via 2D.

## 4. Fasi e verifica di ogni fase

| Fase | Cosa | Verifica |
|---|---|---|
| 1 | Display: legge il framebuffer dalla VRAM e lo presenta (canvas + PNG `--frame`) | un PNG non vuoto con il frame del guest |
| 2 | TA: parsing del flusso a pacchetti da 32 byte, poligoni con vertice/colore | i pacchetti del guest si interpretano (controllo a mano sui byte) |
| 3 | ISP: rasterizzazione dei triangoli, profondita' 1/w, clip | un poligono del guest appare nel frame |
| 4 | TSP: texture (twiddled, VQ, palette, ARGB1555/565/4444, YUV422, stride) | texture del guest nel frame |
| 5 | Trasparenza, punch-through, fog, blending | blending del guest |

## 4b. Specifiche trovate online (verificate)

**"Dreamcast/Dev.Box System Architecture"** (Sega, 1999, 407 pagine) su SegaRetro:
<https://segaretro.org/images/7/78/DreamcastDevBoxSystemArchitecture.pdf>
- §3.7.4: i dati per la TA sono di tre tipi, **Control Parameter**, **Global
  Parameter**, **Vertex Parameter**; ogni elemento fa 32 o 64 byte e i primi 4
  byte sono la **Parameter Control Word** (PCW).
- §3.7.4.4 PCW: byte 31-24 = Para Control Group, 23-16 = Control Obj,
  15-0 = Control. La **Para Control** (31-29 Para Type, 28 End Of Strip,
  27-26 riservato, 25-24 List Type) dice il tipo di parametro. Dai valori
  documentati: 0 = fine lista, 1 = User Tile Clip, 2 = Object List Set,
  5 = Global Parameter (0xA2xx/0xA3xx), 7 = Vertex Parameter (0xExxx/0xFxxx,
  dove 27-24 sceglie la configurazione dei dati del vertice).
- §2.6.5 Fig. 2-11, layout del Global Parameter: 0x00 PCW, 0x04 ISP/TSP
  Instruction Word, 0x08 TSP Instruction Word, 0x0c Texture Control Word,
  0x10-0x14 riservati, 0x18 Current Data Size, 0x1c Next Link Address,
  0x20 Face Color Alpha, 0x24/0x28/0x2c Face Color R/G/B. Formato per
  poligono: Control Parameter (0 o 32 byte) + Global Parameter (32 o 64) +
  Vertex Parameter (96..32*255 byte). Un triangolo vuole almeno 3 Vertex
  Parameter.
- §8.4.2/§3.4: FB_DISPLAY_SIZE = [29:20] modulo, [19:10] altezza-1,
  [9:0] larghezza in parole 32 bit-1; FB_RENDER_MODULO = stride
  (bpp × larghezza)/8; FB_CLIP_X = [26:16] max, [10:0] min.

**"GD-ROM Protocol SPI (Sega Packet Interface) Specifications" Ver. 1.30**
(Sega, 12 gennaio 1999), testo su archive.org:
<https://ia601502.us.archive.org/0/items/SCSISpecificationDocumentsSCSIDocuments/Vendor%20SCSI%20documents/Sega/GD-ROM%20Protocol%20SPI%20%28Sega%20Packet%20Interface%29%20Specifications%20Ver.1.30_djvu.txt>
- Flusso PIO: il master scrive il comando **0xA0** (Packet Command) nel
  registro comando; il drive alza BSY entro 400 ns; quando il master vede
  **DRQ** scrive il pacchetto da **12 byte (6 word)** nel registro dati; poi
  legge lo stato e, se c'è l'errore, il registro Error.
- Comandi pacchetto: SET_MODE 0x12, **GET_TOC 0x14**, CD_OPEN 0x16,
  CD_PLAY 0x20, CD_SEEK 0x21, CD_SCAN 0x22, **CD_READ 0x30**,
  CD_READ 0x31, CD_SCD 0x40.
- "Logical sector number = frame address - 150".
- Pacchetto: byte 0 = comando, byte 4 = Allocation Length, poi
  "Number of transfer sectors" (MSB/LSB).
- Registri ATAPI del drive (dal doc Sega §8.4.4): 0x005F7018 Alternate
  Status, 0x005F7080 Data (16 bit), 0x005F7084 Error/Features,
  0x005F7088 Interrupt Reason/Sector Count, 0x005F708C Sector Number,
  0x005F7090/0x005F7094 Byte Count Low/High, 0x005F7098 Drive Select,
  0x005F709C Status/Command. Nel registro di stato il bit 7 e' BSY;
  "IO|DRQ|CoD = 0|1|1" vuol dire "pronto a ricevere il pacchetto".
  I registri dati si accedono a 16 bit, gli altri a 8 bit.

## 5. Punti ancora da mettere a terra (non inventare)

- **Unita' dell'indirizzo framebuffer**: FB_DISPLAY_ADDR1 e' in parole 32 bit
  o in unita' da 64 bit? Il guest scrive 0x20, troppo piccolo per decidere da
  solo: si verifica sul PNG (frame colorato = indirizzo giusto, rumore = no).
- **Layout TA**: la Parameter Control Word e' ora nota (vedi 4b); resta da
  mettere a terra il significato esatto dei bit 15-0 del Global Parameter
  (la configurazione dei dati del vertice) sui pacchetti reali che il guest
  manda (ne abbiamo 6 dal boot a 40M).
- **VRAM 64 bit interleaved**: le texture sono li' dentro; il runtime oggi
  mappa solo la finestra 32 bit, quindi il decoding delle texture dovrà
  tenere conto dell'interleaving.
- **FB_DISPLAY_SIZE**: `[29:20]` modulo, `[19:10]` altezza-1,
  `[9:0]` larghezza in parole 32 bit-1.

## 6. Ordine di lavoro

1. Fase 1, subito: e' la piu' piccola e rende misurabile il resto.
2. Fase 2 con i pacchetti TA reali del gioco.
3. Fase 3-4 quando il guest scrive STARTRENDER (oggi non e' ancora successo:
   al boot da 40M ci sono 6 pacchetti TA ma niente STARTRENDER).

## 4c. Registri verificati durante il boot (fonti: driver gdrom del kernel Linux)

Il driver `drivers/cdrom/gdrom.c` del kernel Linux (licenza GPL-2.0, usato qui
solo come fonte dei fatti sui registri) dà la mappa esatta del drive:

| Registro | Indirizzo | Note |
|---|---|---|
| ALTSTATUS | 0xA05F7018 | stato alternativo |
| DATA | 0xA05F7080 | dati, 16 bit (6 word = 12 byte di pacchetto) |
| ERROR / features | 0xA05F7084 | |
| INTSEC | 0xA05F7088 | |
| SECNUM | 0xA05F708C | |
| BCL / BCH | 0xA05F7090 / 0xA05F7094 | byte attesi |
| DSEL | 0xA05F7098 | |
| STATUSCOMMAND | 0xA05F709C | qui si scrive 0xA0 (PACKET) |
| DMA STARTADDR | 0xA05F7404 | |
| DMA LENGTH | 0xA05F7408 | |
| DMA DIRECTION | 0xA05F740C | |
| DMA ENABLE | 0xA05F7414 | |
| DMA STATUS | 0xA05F7418 | scrivere 1 avvia il trasferimento |

Flusso del pacchetto (Linux): si scrivono BCL/BCH, poi 0xA0 nel registro
comando, si aspetta DRQ, poi 6 word nel registro dati. Il trasferimento dei
settori avviene con il DMA del drive: STARTADDR/LENGTH/DIRECTION/ENABLE, e un
1 in DMA STATUS avvia la copia in RAM.

Nota: `0x005F7000` è la base fisica (il guest la vede come alias P4
`0xA05F7000`), e i registri DMA stanno a `0x005F7400`, **fuori** dal
blocco dei registri del drive: vanno emulati a parte.

## 4d. Cosa chiede davvero il guest (traccia del boot a 200M)

- **GD-ROM**: il gioco usa le chiamate del BIOS (vettore MISC, r6=0):
  0x18 (INIT), 0x28 (GET_VERS) e 0x11 (READ, con FAD, quanti settori,
  destinazione). Nessuna richiesta di TOC (0x14): il BIOS legge i file
  con la FAD, quindi il TOC non serve al boot.
- **AICA**: `0x005F7800-0x005F7818` **non** è la TA FIFO ma il DMA wave
  (SB_ADSTAG/ADSTAR/ADLEN/ADDIR/ADTRG/ADEN/ADST, spec Sega §2.6.6). Il gioco
  lo usa per lo streaming audio: il flusso audio passa dall'AICA, che va
  emulata (AICA + DMA wave) per sentire la musica del menu.
- **TA**: i pacchetti arrivano col DMA canale 2 (SB_C2DST), non dalla FIFO.
- **Maple**: il gioco scrive i registri 0x005F6Cxx (11 scritture) ma il DMA
  Maple non parte mai, quindi il gioco non riceve lo stato del pad.

## 4e. Cosa manca davvero per il menu

1. Il guest deve arrivare a scrivere **STARTRENDER** (0x005F8014): al boot da
   40M non ci arriva.
2. Servono **ISP/TSP** per trasformare i pacchetti TA in pixel nel
   framebuffer di render.
3. Serve il blocco **display** per presentare il frame (gia' scritto in
   `src/dc/pvr2.rs`, unita' dell'indirizzo ancora da verificare).

## 7. Architettura Renderer 3D Hardware GPU (`wgpu` — NVIDIA GeForce & AMD Radeon)

Lo stato raggiunto fino a `MODE SELECT` (640×480, `bad=0`) utilizza il rasterizer software
CPU in `src/dc/pvr2_ta.rs` e il blit GDI in `src/win.rs`. Per ottenere **60 FPS stabili in gara 3D**
e risoluzioni native/HD/4K su PC x86-64 con GPU **NVIDIA GeForce** e **AMD Radeon**,
il renderer hardware sostituisce solo il backend di rasterizzazione e presentazione mantenendo
invariato il parser della TA list:

1. **API GPU (`wgpu` → Direct3D 12 su Windows, Vulkan su Linux/Windows)**:
   - Un solo backend cross-vendor testato nativamente sui driver **NVIDIA** e **AMD Radeon**.
   - Compatibile con RecompLauncher (`system.windows.graphics: { "d3d12": "12", "vulkan": "1.2" }`, `looks.graphics: "d3d12"`).
2. **Separazione `TaScene` (CPU) → `GpuRenderer` (GPU)**:
   - Il parser TA (`pvr2_ta.rs`) produce liste strutturate per frame (`Opaque`, `PunchThrough`, `Translucent`) con vertici `(x, y, 1/w, u, v, base_rgba, offset_rgba)` e descrittori di stato TSP/TCW.
   - `GpuRenderer` carica vertici/indici in un ring buffer GPU per frame (`wgpu::Buffer`), raggruppa le draw call per stato pipeline/texture e rasterizza su render target MSAA/HD (`640×480` fino a `4K`).
3. **Texture Cache VRAM → GPU**:
   - Chiave `(vram_addr, width, height, pixel_format, scan_order, palette_hash, vram_write_epoch)`.
   - Decode on-demand (twiddled, stride, VQ, paletted 4/8bpp, YUV422) caricato una sola volta in `wgpu::Texture` (RGBA8) e invalidato solo quando DMA/SQ/CPU scrivono sull'intervallo VRAM della texture.
4. **Shader WGSL PVR2**:
   - Proiezione diretta in NDC dalle coordinate schermo Dreamcast (`640×480`) con profondità `1/w` (GreaterEqual, esattamente come ISP PowerVR2).
   - Shading: `Decal` / `Modulate` / `DecalAlpha` / `ModulateAlpha`, colore speculare (`offset_rgba`), alpha test (`PunchThrough`), blending sorgente/destinazione TSP, nebbia lineare/tabellare PVR2.
5. **Fallback 2D / FMV**:
   - Quando la scena non usa la TA (FMV Sofdec / framebuffer 2D scritto direttamente in VRAM), carica il framebuffer VRAM come texture fullscreen GPU ed esegue upscaling bilineare/aspect-preserving (`4:3` / stretch) senza GDI.
6. **Workspace separato (come `curvafaro-launcher`)**:
   - Per preservare la build offline zero-dipendenze del runtime base quando serve, il renderer `wgpu` verrà abilitato tramite feature/crate dedicato (`curvafaro-gpu`) condiviso con il runtime x86-64 AOT.
