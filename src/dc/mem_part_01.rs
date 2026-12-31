use std::collections::HashMap;

pub const RAM_SIZE: usize = 16 * 1024 * 1024;
pub const VRAM_SIZE: usize = 8 * 1024 * 1024;
pub const AICA_SIZE: usize = 2 * 1024 * 1024;
const SB_C2DSTAT: u32 = 0xA05F_6800;
const SB_C2DLEN: u32 = 0xA05F_6804;
const SB_C2DST: u32 = 0xA05F_6808;
const DMAC_SAR2: u32 = 0xFFA0_0020;
const DMAC_DMATCR2: u32 = 0xFFA0_0028;
const DMAC_CHCR2: u32 = 0xFFA0_002C;
const DMAC_DMAOR: u32 = 0xFFA0_0040;
/// P4 CPU-visible address of the SH-4 interrupt event register.
pub const CCN_INTEVT_ADDRESS: u32 = 0xFF00_0028;
const CCN_INTEVT_PHYSICAL: u32 = 0x1F00_0028;
const CCN_INTEVT_MASK: u32 = 0x0000_0FFF;
// SB_ISTNRM bits for opaque, opaque modifier, translucent,
// translucent modifier, and punch-through completion, respectively.
const TA_LIST_END_BITS: [u8; 5] = [7, 8, 9, 10, 21];

/// PowerVR2 Tile Accelerator packet-framing state across DMA/SQ boundaries.
/// Tracks the active list and whether the next 32-byte packet is the second
/// half of a 64-byte polygon header or 64-byte vertex.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TaState {
    Disabled,
    Active {
        list: Option<u8>,
        vertex_64: bool,
        skip_next: bool,
    },
    Unknown,
}

/// Convert a 32-bit VRAM address into the native 64-bit interleaved byte offset.
/// Derived from bwalsh321/dc-recomp (`include/dcrecomp/pvr/pvr.h`, GPL-2.0).
#[inline]
pub fn vram32_offset(addr: u32) -> usize {
    let a = addr & 0x007F_FFFF;
    (((a & 0x3F_FFFC) << 1) | ((a & 0x40_0000) >> 20) | (a & 3)) as usize
}

/// Controller Maple sul porto A. I bit dei tasti sono quelli della console
/// (A=0x04, START=0x08, direzioni 0x10..0x80, Z=0x100, Y=0x200, X=0x400).
#[derive(Clone, Copy)]
pub struct Pad {
    pub buttons: u16,
    pub right_trigger: u8,
    pub left_trigger: u8,
    pub joy_x: u8,
    pub joy_y: u8,
    /// Il controller è inserito nel porto A.
    pub connected: bool,
}

impl Pad {
    pub fn new() -> Pad {
        Pad {
            buttons: 0,
            right_trigger: 0,
            left_trigger: 0,
            joy_x: 128,
            joy_y: 128,
            connected: true,
        }
    }
}

pub struct Memory {
    pub ram: Vec<u8>,
    pub vram: Vec<u8>,
    /// Wave memory dell'AICA: il programma del suono Sega e i dati audio.
    pub aica: Vec<u8>,
    /// Registri dell'AICA (finestra da 32 KB, come in Flycast).
    pub aica_regs: crate::dc::aica::Aica,
    /// Registri dell'interfaccia G2: i quattro canali DMA (AICA, Ext1,
    /// Ext2, Dev) che il guest usa per spostare dati audio e video.
    pub g2: crate::dc::g2::G2,
    /// Il guest ha chiesto il reset dell'ARM7: il ciclo di esecuzione lo fa.
    pub arm_reset_pending: bool,
    /// Il guest tiene l'ARM7 in reset (ARMRST).
    pub arm_hold_pending: bool,
    /// Interrupt AICA consegnati allo SH4.
    pub aica_irq_count: u64,
    /// Volte che l'ARM7 e' stato riavviato dal programma del suono che il
    /// guest ha riscritto (senza ARMRST non arriverebbe nessun reset).
    pub arm_starts: u64,
    /// Registri hardware: scritture e letture tornano indietro.
    pub regs: HashMap<u32, u32>,
    /// Indirizzi letti e scritti dall'ARM7: dicono cosa aspetta il
    /// programma del suono (diagnostica, con la traccia hardware).
    pub arm7_reads: HashMap<u32, u64>,
    pub arm7_writes: HashMap<u32, u64>,
    /// Interfaccia ATA del drive GD-ROM (bus G1, 0x005F7000-0x005F70FF).
    pub ata: crate::dc::gdrom_ata::Ata,
    /// Accessi a zone non ancora emulate (per capire cosa manca).
    pub unmapped: HashMap<u32, u64>,
    pub unmapped_total: u64,
    /// Dettaglio dei primi accessi non emulati: (indirizzo, è una scrittura, valore).
    pub unmapped_log: Vec<(u32, bool, u32)>,
    /// Stato del segnale video del PVR.
    pub video: Video,
    /// Accessi ai registri Holly (0xA05F0000-0xA05F8FFF): (indirizzo, scrittura, valore).
    pub holly_log: Vec<(u32, bool, u32)>,
    /// Per ogni registro Holly: (accessi, ultimo valore, è una scrittura).
    pub holly_stats: std::collections::BTreeMap<u32, (u64, u32, bool)>,
    /// Controller sul bus Maple.
    pub pad: Pad,
    /// Visual Memory Unit (128 KB flash) collegata allo slot 1 della porta A.
    pub vmu: crate::dc::vmu::Vmu,
    /// Comandi Maple eseguiti: "cmd=.. reci=.. len=..".
    pub maple_log: Vec<String>,
    /// DMA Maple completati.
    pub maple_dma_count: u64,
    /// Program counter dell'istruzione in corso, per la traccia hardware.
    pub pc: u32,
    /// Traccia compatta degli accessi hardware: (indirizzo, scrittura) ->
    /// (quante volte, ultimo valore, ultimo PC).
    pub hw_stats: std::collections::BTreeMap<(u32, bool), (u64, u32, u32)>,
    pub hw_trace: bool,
    /// Registri di stato degli interrupt Holly. I bit sono quelli di
    /// holly_intc.h (bit 3 = V blank-in, 4 = V blank-out, 5 = H blank,
    /// 12 = fine Maple DMA, 14 = fine GD-ROM DMA).
    pub istnrm: u32,
    pub istext: u32,
    pub isterr: u32,
    /// Maschere per livello: IML6 = IRL9, IML4 = IRL11, IML2 = IRL13.
    pub iml6nrm: u32,
    pub iml6ext: u32,
    pub iml6err: u32,
    pub iml4nrm: u32,
    pub iml4ext: u32,
    pub iml4err: u32,
    pub iml2nrm: u32,
    pub iml2ext: u32,
    pub iml2err: u32,
    /// Livello e bit pronti per la CPU (0 = nessuno).
    pub irq_level: u8,
    pub irq_bit: u8,
    /// Bit consegnato al gestore, da cancellare quando torna con RTE.
    pub irq_active: Option<u8>,
    pub irq_count: u64,
    pub irq_log: Vec<String>,
    /// SH-4 TMU channels 0/1/2 (P4 0xFFD80000..=0xFFD8002F).
    /// Derived from flyinghead/flycast (`core/hw/sh4/modules/tmu.cpp`, GPL-2.0).
    tmu_tocr: u8,
    tmu_tstr: u8,
    tmu_tcor: [u32; 3],
    pub tmu_tcnt: [u32; 3],
    tmu_tcr: [u16; 3],
    tmu_frac: [u64; 3],
    /// YUV422 packets skipped because the PVR converter does not support them.
    pub yuv_unsupported_packets: u64,
    /// PVR2 YUV420 -> YUV422 converter (`0x1080_0000..=0x10FF_FFFF`).
    /// Derived from flyinghead/flycast (`core/hw/pvr/pvr_mem.cpp`, GPL-2.0).
    yuv_tex_base: u32,
    yuv_tex_ctrl: u32,
    pub yuv_tex_cnt: u32,
    yuv_dest: usize,
    yuv_blockcount: u32,
    yuv_x_curr: usize,
    yuv_y_curr: usize,
    yuv_x_size: usize,
    yuv_y_size: usize,
    yuv_buf: [u8; 512],
    yuv_index: usize,
    pub ta_yuv_dma_count: u64,
    /// Istruzioni emulate (una per tick_video) e ultimo campionamento dei
    /// registri SPG, per capire se il guest interroga in polling.
    pub instr_count: u64,
    pub spg_poll_instr: [u64; 3],
    /// Bit che il guest ha appena cancellato da SB_ISTNRM: e' quelli che poi
    /// aspetta di rivedere alzati (tipicamente il prossimo vertical blank).
    pub istnrm_cleared: u32,
    pub spg_revision: u32,
    pub startrender_write: Option<u32>,
    pub render_done_pending: bool,
    /// TA packets accepted through SH-4 channel-2 DMA or Store Queues, in submission order.
    pub ta_fifo: Vec<(u32, [u8; 32])>,
    /// Double-buffered TA packet streams keyed by `TA_ISP_BASE` / `PARAM_BASE`.
    pub ta_streams: std::collections::BTreeMap<u32, Vec<[u8; 32]>>,
    /// Exact packet vector consumed by the most recent STARTRENDER write.
    pub last_render_packets: Vec<[u8; 32]>,
    ta_current_isp_base: u32,
    /// SH-4 Store Queues (64 bytes, 2 x 32-byte bursts) and QACR0/QACR1.
    sq: [u8; 64],
    qacr0: u32,
    qacr1: u32,
    pub sq_flush_count: u64,
    pub render_count: u64,
    pub last_render_stats: crate::dc::pvr2_ta::RenderStats,
    /// When true, `STARTRENDER` extracts a GPU `TaScene` instead of CPU-rasterizing every pixel.
    pub gpu_scene_only: bool,
    /// Most recent parsed PVR2 TA scene for hardware GPU rendering.
    pub last_ta_scene: Option<crate::dc::pvr2_ta::TaScene>,
    /// Monotonic VRAM write counter + per-32KB-page dirty stamps (8 MB / 32 KB = 256 pages)
    /// so GPU texture extraction skips re-decoding unchanged textures across 3D frames.
    pub vram_gen: u64,
    pub vram_page_gen: [u64; 256],
    /// Monotonic PVR2 palette RAM write counter (0x005F_9000..0x005F_A000).
    pub pal_gen: u64,
    /// Persistent decoded RGBA8 texture cache keyed by `(tsp, tcw, stride)`.
    pub decoded_tex_cache: std::collections::HashMap<u64, std::sync::Arc<crate::dc::pvr2_ta::GpuTexture>>,
    /// Registri PVR2 che il guest ha scritto, per capire la configurazione
    /// del display e del render: (indirizzo, valore).
    pub pvr_writes: Vec<(u32, u32)>,
    /// Contatori dei cicli interni: servono a capire dove va il tempo
    /// quando il boot rallenta (iterazioni del clock video, della DMA Maple,
    /// pacchetti TA elaborati, accessi hardware).
    pub stat_video_iters: u64,
    pub stat_maple_iters: u64,
    pub stat_ta_pkgs: u64,
    pub stat_hw_reads: u64,
    pub stat_hw_writes: u64,
    ta_state: TaState,
    pub ta_dma_count: u64,
    pub ta_tex_dma_count: u64,
    pub ta_tex_bytes: u64,
    /// AICA real-time clock (seconds since 1950-01-01) and write-enable latch.
    pub rtc_secs: u32,
    pub rtc_write_enable: u32,
    pub dma_trace: bool,
    /// Optional bounded trace of guest writes preceding channel-2 starts.
    dma_setup_trace_remaining: usize,
}

/// Timing video: un frame dura `steps_per_frame` istruzioni; il vertical blank
/// occupa la prima parte del frame. Il gioco aspetta questo segnale per
/// sincronizzarsi (registro SPG_STATUS, bit 0 e 3) e per gli interrupt Holly
/// (SB_ISTNRM bit 3 = V blank-in, bit 4 = V blank-out, bit 5 = H blank).
pub struct Video {
    pub position: u64,
    pub frame: u64,
    pub steps_per_frame: u64,
    pub steps_per_line: u64,
    /// Riga di scansione corrente e posizione della prossima: il contatore
    /// evita le divisioni a 64 bit a ogni istruzione.
    scanline: u32,
    next_line_at: u64,
    pub vblank: bool,
    pub field: u32,
    pub spg_load: u32,
    pub spg_vblank_int: u32,
    pub spg_hblank_int: u32,
    pub spg_vblank: u32,
    pub spg_control: u32,
    pub spg_revision: u32,
    /// Iterazioni dell'avanzamento a riga nell'ultimo tick: se il numero
    /// explode, il clock video e' il collo di bottiglia.
    pub iters: u64,
}

const VIDEO_VBLANK_IN: u32 = 1 << 3;
const VIDEO_VBLANK_OUT: u32 = 1 << 4;
const VIDEO_HBLANK: u32 = 1 << 5;

impl Video {
    pub fn new() -> Video {
        // Sega GT è la versione europea: 50 Hz PAL. Il timing vero viene dai
        // registri SPG, come nello Spg di MSR/dreamcomp (GPL-2.0; Flycast
        // spg.cpp, GPL-2.0): qui restano i valori di reset.
        let steps = 4_000_000u64;
        let load = 0x0106_0359u32;
        let lines = (((load >> 16) & 0x3FF) + 1) as u64;
        let steps_per_line = steps / lines;
        Video {
            position: 0,
            frame: 0,
            // Il frame dura quante righe: se la griglia delle righe è più
            // corta del frame, il clock non raggiunge mai la fine della
            // griglia e il ciclo che avanza le righe non termina.
            steps_per_frame: steps_per_line * lines,
            steps_per_line,
            scanline: 0,
            next_line_at: steps_per_line,
            vblank: true,
            field: 0,
            spg_load: load,
            spg_vblank_int: 0x0015_0104,
            spg_hblank_int: 0,
            spg_vblank: 0x0015_0104,
            spg_control: 0,
            spg_revision: 0,
            iters: 0,
        }
    }

    /// Applica SPG_LOAD/SPG_VBLANK_INT/SPG_VBLANK/SPG_CONTROL scritti dal gioco.
    pub fn configure(&mut self, load: u32, vblank_int: u32, vblank: u32, control: u32) {
        let lines = (((load >> 16) & 0x3FF) + 1) as u64;
        self.spg_load = load;
        self.spg_vblank_int = vblank_int;
        self.spg_vblank = vblank;
        self.spg_control = control;
        self.steps_per_line = (self.steps_per_frame / lines.max(1)).max(1);
        // Il frame dura esattamente quante righe: la griglia delle righe deve
        // coprire tutto il frame, altrimenti il clock video entra in un ciclo
        // che non termina (la riga finale non arriva mai).
        self.steps_per_frame = self.steps_per_line * lines;
        self.scanline = (self.position / self.steps_per_line).min(self.lines() - 1) as u32;
        self.next_line_at = (self.scanline as u64 + 1) * self.steps_per_line;
    }

    fn lines(&self) -> u64 {
        (((self.spg_load >> 16) & 0x3FF) + 1) as u64
    }

    fn line(&self) -> u32 {
        self.scanline
    }

    fn vsync(&self) -> bool {
        let start = self.spg_vblank & 0x3FF;
        let end = (self.spg_vblank >> 16) & 0x3FF;
        let line = self.line();
        line >= start || line < end
    }

    /// Avanza il tempo e restituisce i bit Holly della nuova linea.
    pub fn tick(&mut self, steps: u64) -> u32 {
        self.iters = 0;
        let before = self.scanline;
        self.position += steps;
        if self.position >= self.steps_per_frame {
            self.position -= self.steps_per_frame;
            self.frame += 1;
            self.field ^= 1;
            self.scanline = 0;
            self.next_line_at = self.steps_per_line;
        }
        while self.position >= self.next_line_at {
            self.iters += 1;
            self.scanline += 1;
            self.next_line_at += self.steps_per_line;
            if self.scanline as u64 >= self.lines() {
                self.scanline = 0;
                self.next_line_at = self.steps_per_line;
            }
        }
        let after = self.scanline;
        if after == before {
            return 0;
        }
        let in_line = self.spg_vblank_int & 0x3FF;
        let out_line = (self.spg_vblank_int >> 16) & 0x3FF;
        let hblank_mode = (self.spg_hblank_int >> 12) & 3;
        let hblank_line = self.spg_hblank_int & 0x3FF;
        let mut events = 0;
        if after == in_line {
            self.vblank = true;
            events |= VIDEO_VBLANK_IN;
        }
        if after == out_line {
            self.vblank = false;
            events |= VIDEO_VBLANK_OUT;
        }
        // Mode 0 matches one scanline; mode 2 interrupts every scanline.
        if hblank_mode == 2 || (hblank_mode == 0 && after == hblank_line) {
            events |= VIDEO_HBLANK;
        }
        events
    }

    pub fn steps_to_next_line(&self) -> u64 {
        self.next_line_at.saturating_sub(self.position).max(1)
    }

    pub fn in_vblank(&self) -> bool {
        self.vblank || self.vsync()
    }

    /// SPG_STATUS: scanline, field, blank e vsync come lo Spg di MSR/dreamcomp.
    pub fn status(&self) -> u32 {
        let line = self.line();
        let blank = self.vsync();
        line | ((self.field & 1) << 10) | ((blank as u32) << 11) | ((self.vsync() as u32) << 13)
    }
}

