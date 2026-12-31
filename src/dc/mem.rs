//! Mappa di memoria del Dreamcast.
//!
//! La RAM principale (16 MB) è visibile in tre finestre: 0x8C000000 (in cache),
//! 0xAC000000 (senza cache) e 0x0C000000 (specchio). La VRAM del PVR sta a
//! 0xA5000000 (texture) e 0xA6000000 (framebuffer), la RAM dell'AICA a
//! 0xA0800000. Tutto il resto è hardware: i registri vengono conservati, ma
//! gli accessi non ancora emulati vengono contati per sapere cosa manca.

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

impl Memory {
    pub fn new() -> Memory {
        Memory {
            ram: vec![0; RAM_SIZE],
            vram: vec![0; VRAM_SIZE],
            aica: vec![0; AICA_SIZE],
            aica_regs: crate::dc::aica::Aica::new(),
            g2: crate::dc::g2::G2::new(),
            arm_reset_pending: false,
            arm_hold_pending: false,
            aica_irq_count: 0,
            arm_starts: 0,
            regs: HashMap::new(),
            arm7_reads: HashMap::new(),
            arm7_writes: HashMap::new(),
            ata: crate::dc::gdrom_ata::Ata::new(),
            unmapped: HashMap::new(),
            unmapped_total: 0,
            unmapped_log: Vec::new(),
            video: Video::new(),
            holly_log: Vec::new(),
            holly_stats: std::collections::BTreeMap::new(),
            pad: Pad::new(),
            vmu: crate::dc::vmu::Vmu::new(),
            maple_log: Vec::new(),
            maple_dma_count: 0,
            pc: 0,
            hw_stats: std::collections::BTreeMap::new(),
            hw_trace: false,
            istnrm: 0,
            istext: 0,
            isterr: 0,
            iml6nrm: 0,
            iml6ext: 0,
            iml6err: 0,
            iml4nrm: 0,
            iml4ext: 0,
            iml4err: 0,
            iml2nrm: 0,
            iml2ext: 0,
            iml2err: 0,
            irq_level: 0,
            irq_bit: 0,
            irq_active: None,
            irq_count: 0,
            irq_log: Vec::new(),
            tmu_tocr: 0,
            tmu_tstr: 0,
            tmu_tcor: [0xFFFF_FFFF; 3],
            tmu_tcnt: [0xFFFF_FFFF; 3],
            tmu_tcr: [0; 3],
            tmu_frac: [0; 3],
            yuv_unsupported_packets: 0,
            yuv_tex_base: 0,
            yuv_tex_ctrl: 0,
            yuv_tex_cnt: 0,
            yuv_dest: 0,
            yuv_blockcount: 0,
            yuv_x_curr: 0,
            yuv_y_curr: 0,
            yuv_x_size: 0,
            yuv_y_size: 0,
            yuv_buf: [0; 512],
            yuv_index: 0,
            ta_yuv_dma_count: 0,
            instr_count: 0,
            spg_poll_instr: [u64::MAX; 3],
            istnrm_cleared: 0,
            spg_revision: 0,
            startrender_write: None,
            render_done_pending: false,
            ta_fifo: Vec::new(),
            ta_streams: std::collections::BTreeMap::new(),
            last_render_packets: Vec::new(),
            ta_current_isp_base: 0,
            sq: [0; 64],
            qacr0: 0,
            qacr1: 0,
            sq_flush_count: 0,
            render_count: 0,
            last_render_stats: crate::dc::pvr2_ta::RenderStats::default(),
            gpu_scene_only: false,
            last_ta_scene: None,
            vram_gen: 1,
            vram_page_gen: [1; 256],
            pal_gen: 1,
            decoded_tex_cache: std::collections::HashMap::new(),
            pvr_writes: Vec::new(),
            stat_video_iters: 0,
            stat_maple_iters: 0,
            stat_ta_pkgs: 0,
            stat_hw_reads: 0,
            stat_hw_writes: 0,
            ta_state: TaState::Disabled,
            ta_dma_count: 0,
            ta_tex_dma_count: 0,
            ta_tex_bytes: 0,
            rtc_secs: 0x5E5B_0000,
            rtc_write_enable: 0,
            dma_trace: std::env::var_os("SEGAGT_DMA_TRACE").is_some(),
            dma_setup_trace_remaining: if std::env::var_os("SEGAGT_DMA_SETUP_TRACE").is_some() { 128 } else { 0 },
        }
    }

    /// Stamps one 32 KB VRAM page as modified for GPU texture-cache invalidation.
    #[inline(always)]
    pub fn mark_vram_dirty(&mut self, offset: usize) {
        self.vram_gen = self.vram_gen.wrapping_add(1);
        self.vram_page_gen[(offset & (VRAM_SIZE - 1)) >> 15] = self.vram_gen;
    }

    /// Stamps all 32 KB VRAM pages intersecting `[start, start + len)` as modified.
    #[inline]
    pub fn mark_vram_range_dirty(&mut self, start: usize, len: usize) {
        if len == 0 {
            return;
        }
        self.vram_gen = self.vram_gen.wrapping_add(1);
        let gen = self.vram_gen;
        if len >= VRAM_SIZE {
            self.vram_page_gen.fill(gen);
            return;
        }
        let mut pos = start & (VRAM_SIZE - 1);
        let mut rem = len;
        while rem > 0 {
            self.vram_page_gen[(pos & (VRAM_SIZE - 1)) >> 15] = gen;
            let step = (32_768 - (pos & 32_767)).min(rem);
            pos = pos.wrapping_add(step);
            rem -= step;
        }
    }

    /// Returns the maximum VRAM generation across all 32 KB pages intersecting `[start, start + len)`.
    #[inline]
    pub fn vram_max_gen(&self, start: u32, len: usize) -> u64 {
        let len = len.max(1);
        if len >= VRAM_SIZE {
            return self.vram_gen;
        }
        let mut pos = (start as usize) & (VRAM_SIZE - 1);
        let mut rem = len;
        let mut max_gen = 0u64;
        while rem > 0 {
            let g = self.vram_page_gen[(pos & (VRAM_SIZE - 1)) >> 15];
            if g > max_gen {
                max_gen = g;
            }
            let step = (32_768 - (pos & 32_767)).min(rem);
            pos = pos.wrapping_add(step);
            rem -= step;
        }
        max_gen
    }

    /// Ricalcola il livello di interrupt pronto per la CPU: il bit più basso
    /// fra quelli in attesa e non mascherati, con la priorità della console
    /// (IML6 = IRL9 vale 6, IML4 = IRL11 vale 4, IML2 = IRL13 vale 2).
    fn recalc_irq(&mut self) {
        let nrm = self.istnrm;
        let ext = self.istext;
        let (lvl, bit) = if (nrm & self.iml6nrm) != 0 {
            (6u8, (nrm & self.iml6nrm).trailing_zeros() as u8)
        } else if (ext & self.iml6ext) != 0 {
            (6u8, 32 + (ext & self.iml6ext).trailing_zeros() as u8)
        } else if (nrm & self.iml4nrm) != 0 {
            (4u8, (nrm & self.iml4nrm).trailing_zeros() as u8)
        } else if (ext & self.iml4ext) != 0 {
            (4u8, 32 + (ext & self.iml4ext).trailing_zeros() as u8)
        } else if (nrm & self.iml2nrm) != 0 {
            (2u8, (nrm & self.iml2nrm).trailing_zeros() as u8)
        } else if (ext & self.iml2ext) != 0 {
            (2u8, 32 + (ext & self.iml2ext).trailing_zeros() as u8)
        } else {
            (0u8, 0u8)
        };
        self.irq_level = lvl;
        self.irq_bit = bit;
    }

    /// Alza uno o più bit di SB_ISTNRM (come l'hardware Holly).
    pub fn raise_ist(&mut self, bits: u32) {
        self.istnrm |= bits;
        self.recalc_irq();
    }

    pub fn diag_hw_summary(&self) -> String {
        format!(
            "TMU tstr=0x{:02x} tcnt0=0x{:08x} tcr0=0x{:04x} | TA state={:?} isp_base=0x{:08x} | Holly istnrm=0x{:08x} iml6=0x{:08x} iml4=0x{:08x} iml2=0x{:08x} active={:?} | C2 tex_dma={} bytes={}",
            self.tmu_tstr,
            self.tmu_tcnt[0],
            self.tmu_tcr[0],
            self.ta_state,
            self.ta_current_isp_base,
            self.istnrm,
            self.iml6nrm,
            self.iml4nrm,
            self.iml2nrm,
            self.irq_active,
            self.ta_tex_dma_count,
            self.ta_tex_bytes,
        )
    }

    /// Cancella i bit scritti in SB_ISTNRM (scrivere 1 cancella).
    pub fn clear_ist(&mut self, bits: u32) {
        self.istnrm &= !bits;
        self.recalc_irq();
    }

    /// Indirizzo del gestore installato dal gioco per un bit di SB_ISTNRM.
    /// La BIOS tiene la tabella dei gestori a 0x8C000200 (un puntatore per bit).
    pub fn irq_handler(&self, bit: u8) -> u32 {
        let at = 0x200 + (bit as usize) * 4;
        if at + 4 <= self.ram.len() {
            u32::from_le_bytes([self.ram[at], self.ram[at + 1], self.ram[at + 2], self.ram[at + 3]])
        } else {
            0
        }
    }

    /// Ritorno da interrupt: cancella il bit che era stato consegnato.
    pub fn on_rte(&mut self) {
        // RTE restores CPU state; Holly interrupt status is cleared only by a
        // device event or an explicit write-one-to-clear to SB_ISTNRM.
        self.irq_active = None;
    }

    /// Avanza il tempo video; a ogni evento alza il bit corrispondente di
    /// SB_ISTNRM, come fa Holly, e a ogni nuovo frame esegue il Maple DMA
    /// sincronizzato col vertical blank.
    #[inline(always)]
    pub fn tick_video(&mut self, steps: u64) {
        self.instr_count = self.instr_count.wrapping_add(steps);
        let next_pos = self.video.position + steps;
        if (self.tmu_tstr & 7) == 0
            && !self.render_done_pending
            && self.spg_revision == self.video.spg_revision
            && next_pos < self.video.next_line_at
        {
            self.video.position = next_pos;
            return;
        }
        self.tick_video_clock_slow(steps);
    }

    /// Advances logical SH-4 time and video state for side-effect-free skipped instructions.
    pub fn advance_skipped_instructions(&mut self, steps: u64) {
        self.instr_count = self.instr_count.wrapping_add(steps);
        self.tick_video_clock(steps);
    }

    /// True while any SH-4 timer can underflow during a video-time fast-forward.
    #[inline(always)]
    pub fn any_tmu_running(&self) -> bool {
        self.tmu_tstr & 0x7 != 0
    }

    /// Avanza il clock video di una riga se il guest sta interrogando in
    /// polling il registro indicato: su hardware l'attesa brucia un frame
    /// intero di cicli, qui il clock avanza e il conteggio istruzioni no.
    fn poll_step(&mut self, idx: usize) {
        if self.instr_count.wrapping_sub(self.spg_poll_instr[idx]) < 32 {
            self.tick_video_clock(self.video.steps_per_line);
        }
        self.spg_poll_instr[idx] = self.instr_count;
    }

    /// Avanza il clock video e gli interrupt senza consumare un'istruzione:
    /// serve per i salti di attesa del guest, che su hardware bruciano tempo.
    pub fn tick_video_clock(&mut self, steps: u64) {
        self.tick_video_clock_slow(steps);
    }

    #[cold]
    #[inline(never)]
    fn tick_video_clock_slow(&mut self, steps: u64) {
        self.tick_tmu(steps);
        if self.render_done_pending {
            self.render_done_pending = false;
            self.raise_ist(0x7);
        }
        if self.spg_revision != self.video.spg_revision {
            let load = self.pvr_reg(0x005F_80D8);
            let vblank_int = self.pvr_reg(0x005F_80CC);
            let vblank = self.pvr_reg(0x005F_80DC);
            let control = self.pvr_reg(0x005F_80D0);
            self.video.configure(
                if load == 0 { 0x0106_0359 } else { load },
                if vblank_int == 0 { 0x0015_0104 } else { vblank_int },
                if vblank == 0 { 0x0015_0104 } else { vblank },
                control,
            );
            self.video.spg_hblank_int = self.pvr_reg(0x005F_80C8);
            self.video.spg_revision = self.spg_revision;
        }
        let events = self.video.tick(steps);
        self.stat_video_iters += self.video.iters;
        if events != 0 {
            self.raise_ist(events);
        }
        if events & VIDEO_VBLANK_IN != 0 {
            self.maple_vblank();
        }
    }

    pub fn pvr_reg(&self, phys: u32) -> u32 {
        let p4 = phys | 0xA000_0000;
        self.regs.get(&p4).or_else(|| self.regs.get(&phys)).copied().unwrap_or(0)
    }

    #[inline]
    fn register_value(&self, address: u32) -> u32 {
        let address = address & !3;
        let physical = address & 0x1FFF_FFFF;
        let p4 = physical | 0xA000_0000;
        self.regs
            .get(&address)
            .or_else(|| self.regs.get(&p4))
            .or_else(|| self.regs.get(&physical))
            .copied()
            .unwrap_or(0)
    }

    fn submit_ta_packet(&mut self, dst: u32, packet: [u8; 32]) {
        self.stat_ta_pkgs += 1;
        if self.ta_fifo.len() < 65_536 {
            self.ta_fifo.push((dst, packet));
        }
        self.ta_streams.entry(self.ta_current_isp_base).or_default().push(packet);
        self.accept_ta_packet(&packet);
    }

    fn accept_ta_packet(&mut self, packet: &[u8; 32]) {
        use TaState::*;
        let (active_list, vertex_64, skip_next) = match self.ta_state {
            Disabled | Unknown => return,
            Active { list, vertex_64, skip_next } => (list, vertex_64, skip_next),
        };
        if skip_next {
            self.ta_state = Active { list: active_list, vertex_64, skip_next: false };
            return;
        }
        let pcw = u32::from_le_bytes(packet[..4].try_into().unwrap());
        let parameter = pcw >> 29;
        let packet_list = ((pcw >> 24) & 7) as u8;
        match parameter {
            // Flycast ta.cpp:222-233: End-of-List always finishes the active list,
            // or the list named in PCW bits 26..24 when no list is active (empty list),
            // ignoring any stale Store Queue residue in bytes 4..32.
            0 => {
                let list = active_list.or(Some(packet_list));
                if let Some((list, &bit)) = list.and_then(|list| {
                    TA_LIST_END_BITS.get(list as usize).map(|bit| (list, bit))
                }) {
                    self.raise_ist(1 << bit);
                    if self.dma_trace {
                        eprintln!("TA EOL pc={:08x} list={list} irq_bit={bit} status={:08x}", self.pc, self.istnrm);
                    }
                }
                self.ta_state = Active { list: None, vertex_64: false, skip_next: false };
            }
            1 | 2 => {} // 32-byte tile-clip and object-list-set controls
            4 => {
                let list = active_list.unwrap_or(packet_list);
                if (list as usize) >= TA_LIST_END_BITS.len() {
                    self.ta_state = Unknown;
                    return;
                }
                if list == 1 || list == 3 {
                    self.ta_state = Active { list: Some(list), vertex_64: true, skip_next: false };
                    return;
                }
                let col = (pcw >> 4) & 3;
                let off = (pcw & 4) != 0;
                let tex = (pcw & 8) != 0;
                let vol = (pcw & 0x40) != 0;
                if vol && col == 1 {
                    self.ta_state = Unknown;
                    return;
                }
                let header_64 = (!vol && col == 2 && tex && off) || (vol && col == 2);
                let v64 = tex && ((!vol && col == 1) || vol);
                self.ta_state = Active { list: Some(list), vertex_64: v64, skip_next: header_64 };
            }
            5 => {
                let list = active_list.unwrap_or(packet_list);
                if list == 1 || list == 3 || list > 4 {
                    self.ta_state = Unknown;
                    return;
                }
                self.ta_state = Active { list: Some(list), vertex_64: true, skip_next: false };
            }
            7 => {
                if active_list.is_some() {
                    self.ta_state = Active { list: active_list, vertex_64, skip_next: vertex_64 };
                } else {
                    self.ta_state = Unknown;
                }
            }
            _ => self.ta_state = Unknown,
        }
    }

    /// Execute Holly's direct-list channel-2 DMA when SB_C2DST is started.
    /// TA data is retained as 32-byte packets for the PVR path to consume.
    fn start_ta_dma_ch2(&mut self) {
        let dmaor = self.register_value(DMAC_DMAOR);
        if self.dma_trace {
            eprintln!("C2 start pc={:08x} dmaor={dmaor:08x} sar2={:08x} dst={:08x} len={:08x}", self.pc, self.register_value(DMAC_SAR2), self.register_value(SB_C2DSTAT), self.register_value(SB_C2DLEN));
        }
        if dmaor & 0x0000_8201 != 0x0000_8201 {
            if self.dma_trace { eprintln!("C2 rejected: DMAOR"); }
            return;
        }

        let source = self.register_value(DMAC_SAR2) & 0x1FFF_FFE0;
        let destination_register = self.register_value(SB_C2DSTAT);
        let destination = destination_register & 0x01FF_FFE0;
        let length = self.register_value(SB_C2DLEN) as usize;

        // Channel 2 handles both the TA polygon FIFO (bit 24 clear) and
        // direct VRAM/texture uploads at 0x11000000-0x117FFFFF.
        if source >> 26 != 3 || length > RAM_SIZE {
            if self.dma_trace { eprintln!("C2 not handled: ram={} oversized={}", source >> 26 == 3, length > RAM_SIZE); }
            return;
        }

        let source_offset = (source & 0x00FF_FFFF) as usize;
        if (destination_register & 0x1F80_0000) == 0x1100_0000 {
            let vram_dst = (destination_register & 0x007F_FFE0) as usize;
            for i in 0..length {
                let b = self.ram[(source_offset + i) & (RAM_SIZE - 1)];
                self.vram[(vram_dst + i) & (VRAM_SIZE - 1)] = b;
            }
            self.mark_vram_range_dirty(vram_dst, length);
            self.ta_tex_dma_count += 1;
            self.ta_tex_bytes += length as u64;
            self.regs.insert(DMAC_SAR2, source.wrapping_add(length as u32));
            self.regs.insert(DMAC_DMATCR2, 0);
            let chcr = self.register_value(DMAC_CHCR2);
            self.regs.insert(DMAC_CHCR2, chcr | 0x2); // TE: transfer complete
            self.regs.insert(SB_C2DST, 0);
            self.regs.insert(SB_C2DLEN, 0);
            self.raise_ist(1 << 19); // Holly channel-2 DMA completion
            if self.dma_trace { eprintln!("C2 completed route=VRAM dst={vram_dst:06x} bytes={length} completion_status={:08x}", self.istnrm); }
            return;
        }

        if (destination_register & 0x1F80_0000) == 0x1080_0000 {
            for packet_index in 0..(length / 32) {
                let mut packet = [0; 32];
                let packet_offset = (source_offset + packet_index * 32) & (RAM_SIZE - 1);
                for (byte_index, byte) in packet.iter_mut().enumerate() {
                    *byte = self.ram[(packet_offset + byte_index) & (RAM_SIZE - 1)];
                }
                self.yuv_push_packet(&packet);
            }
            self.ta_yuv_dma_count += 1;
            self.regs.insert(DMAC_SAR2, source.wrapping_add(length as u32));
            self.regs.insert(DMAC_DMATCR2, 0);
            let chcr = self.register_value(DMAC_CHCR2);
            self.regs.insert(DMAC_CHCR2, chcr | 0x2); // TE: transfer complete
            self.regs.insert(SB_C2DST, 0);
            self.regs.insert(SB_C2DLEN, 0);
            self.raise_ist(1 << 19); // Holly channel-2 DMA completion
            if self.dma_trace { eprintln!("C2 completed route=YUV packets={} yuv_cnt={} unsupported_packets={} completion_status={:08x}", length / 32, self.yuv_tex_cnt, self.yuv_unsupported_packets, self.istnrm); }
            return;
        }

        if destination_register & 0x0100_0000 != 0 {
            if self.dma_trace { eprintln!("C2 not handled: texture=true dst={destination_register:08x}"); }
            return;
        }
        for packet_index in 0..(length / 32) {
            let mut packet = [0; 32];
            let packet_offset = (source_offset + packet_index * 32) & (RAM_SIZE - 1);
            for (byte_index, byte) in packet.iter_mut().enumerate() {
                *byte = self.ram[(packet_offset + byte_index) & (RAM_SIZE - 1)];
            }
            if self.dma_trace {
                let words: [u32; 8] = std::array::from_fn(|i| {
                    u32::from_le_bytes(packet[i * 4..i * 4 + 4].try_into().unwrap())
                });
                eprintln!("TA packet pc={:08x} index={} src={:08x} dst={destination:08x} words={words:08x?}", self.pc, packet_index, source.wrapping_add((packet_index * 32) as u32));
            }
            self.submit_ta_packet(destination, packet);
        }

        self.ta_dma_count += 1;
        self.regs.insert(DMAC_SAR2, source.wrapping_add(length as u32));
        self.regs.insert(DMAC_DMATCR2, 0);
        let chcr = self.register_value(DMAC_CHCR2);
        self.regs.insert(DMAC_CHCR2, chcr | 0x2); // TE: transfer complete
        self.regs.insert(SB_C2DST, 0);
        self.regs.insert(SB_C2DLEN, 0);
        self.raise_ist(1 << 19); // Holly channel-2 DMA completion
        if self.dma_trace { eprintln!("C2 completed route=TA packets={} completion_status={:08x}", length / 32, self.istnrm); }
    }

    fn note_spg_write(&mut self, addr: u32) {
        let phys = addr & 0x1FFF_FFFF;
        if (0x005F_80C8..=0x005F_80E0).contains(&phys) {
            self.spg_revision = self.spg_revision.wrapping_add(1);
        }
    }

    /// Legge un registro di stato/maschera degli interrupt Holly, se
    /// l'indirizzo è uno di quelli.
    fn holly_int_read(&mut self, phys: u32) -> Option<u32> {
        let v = match phys {
            0x005F_6900 => (self.istnrm & 0x3FFF_FFFF)
                | if self.istext != 0 { 0x4000_0000 } else { 0 }
                | if self.isterr != 0 { 0x8000_0000 } else { 0 },
            0x005F_6904 => self.istext,
            0x005F_6908 => self.isterr,
            0x005F_6910 => self.iml2nrm,
            0x005F_6914 => self.iml2ext,
            0x005F_6918 => self.iml2err,
            0x005F_6920 => self.iml4nrm,
            0x005F_6924 => self.iml4ext,
            0x005F_6928 => self.iml4err,
            0x005F_6930 => self.iml6nrm,
            0x005F_6934 => self.iml6ext,
            0x005F_6938 => self.iml6err,
            _ => return None,
        };
        Some(v)
    }

    /// Scrive un registro di stato/maschera degli interrupt Holly.
    fn holly_int_write(&mut self, phys: u32, v: u32) -> bool {
        match phys {
            // scrivere 1 cancella il bit di stato
            0x005F_6900 => {
                self.istnrm &= !v;
                self.istnrm_cleared = v;
                self.recalc_irq();
            }
            // ISTEXT non si cancella scrivendo (lo fa il dispositivo)
            0x005F_6904 => {}
            0x005F_6908 => {
                self.isterr &= !v;
                self.recalc_irq();
            }
            0x005F_6910 => self.iml2nrm = v,
            0x005F_6914 => self.iml2ext = v,
            0x005F_6918 => self.iml2err = v,
            0x005F_6920 => self.iml4nrm = v,
            0x005F_6924 => self.iml4ext = v,
            0x005F_6928 => self.iml4err = v,
            0x005F_6930 => self.iml6nrm = v,
            0x005F_6934 => self.iml6ext = v,
            0x005F_6938 => self.iml6err = v,
            _ => return false,
        }
        self.recalc_irq();
        true
    }

    /// Se il gioco ha abilitato il trigger di vblank, esegue il Maple DMA.
    fn maple_vblank(&mut self) {
        let reg = |m: &Memory, a: u32| m.regs.get(&a).copied().unwrap_or(0);
        if reg(self, 0xA05F_6C14) & 1 != 0 && reg(self, 0xA05F_6C10) == 1 {
            self.maple_dma();
        }
    }

    /// Scrittura nella finestra dei registri Maple: il gioco avvia il DMA
    /// scrivendo SB_MDST (0xA05F6C18).
    fn maple_write(&mut self, addr: u32) {
        let a = addr & 0x1FFF_FFFF;
        if !(0x005F_6C00..=0x005F_6CFF).contains(&a) {
            return;
        }
        if self.maple_log.len() < 40 {
            let v = self.regs.get(&(addr & !3)).copied().unwrap_or(0);
            self.maple_log.push(format!("w 0x{a:08x} = 0x{v:08x}"));
        }
        if a == 0x005F_6C18 {
            let start = self.regs.get(&0xA05F_6C18).copied().unwrap_or(0);
            let enable = self.regs.get(&0xA05F_6C14).copied().unwrap_or(0);
            if start & 1 != 0 && enable & 1 != 0 {
                self.maple_dma();
            }
        }
    }

    /// Esegue la tabella comandi puntata da SB_MDSTAR e scrive le risposte
    /// dei dispositivi. Formato: header1, indirizzo risposta, frame comando.
    fn maple_dma(&mut self) {
        let mut addr = self.regs.get(&0xA05F_6C04).copied().unwrap_or(0) & 0x1FFF_FFE0;
        if addr == 0 {
            return;
        }
        loop {
            self.stat_maple_iters += 1;
            let header = self.read32(addr);
            let dest = self.read32(addr.wrapping_add(4)) & 0x1FFF_FFE0;
            let last = header >> 31 != 0;
            let plen = ((header & 0xFF) + 1) as u32;
            let op = (header >> 8) & 7;
            let bus = (header >> 16) & 3;
            if op == 0 {
                let frame = self.read32(addr.wrapping_add(8));
                let command = frame & 0xFF;
                let reci = (frame >> 8) & 0xFF;
                let sender = (frame >> 16) & 0xFF;
                let mut in_args = Vec::with_capacity(plen.saturating_sub(1) as usize);
                for i in 1..plen {
                    in_args.push(self.read32(addr.wrapping_add(8 + i * 4)));
                }
                let reply = if bus == 0 && (reci & 0x20) != 0 {
                    let (code, payload) = self.maple_reply(command, reci);
                    let reply_reci = if self.vmu.connected { reci | 0x01 } else { reci };
                    Some((code, reply_reci, payload))
                } else if bus == 0 && (reci & 0x01) != 0 && self.vmu.connected {
                    let (code, payload) = self.vmu.handle_maple(command, &in_args);
                    Some((code, reci, payload))
                } else {
                    None
                };
                if let Some((code, reply_reci, payload)) = reply {
                    self.maple_log.push(format!(
                        "bus={bus} cmd=0x{command:02x} reci=0x{reci:02x} len={plen} reply=0x{code:02x} {} byte",
                        payload.len()
                    ));
                    if dest != 0 {
                        let words = (payload.len() / 4) as u32;
                        self.write32(
                            dest,
                            (code as u32) | (sender << 8) | (reply_reci << 16) | (words << 24),
                        );
                        for (i, chunk) in payload.chunks(4).enumerate() {
                            let mut w = [0u8; 4];
                            w[..chunk.len()].copy_from_slice(chunk);
                            self.write32(dest.wrapping_add(4 + i as u32 * 4), u32::from_le_bytes(w));
                        }
                    }
                } else if dest != 0 {
                    self.write32(dest, 0xFFFF_FFFF);
                }
            }
            addr = addr.wrapping_add(if op == 0 { (2 + plen) * 4 } else { 4 });
            if last || addr < 0x0C00_0000 || addr > 0x0FFF_FFFF {
                break;
            }
        }
        self.regs.insert(0xA05F_6C18, 0);
        // SB_ISTNRM bit 12 = fine Maple DMA.
        self.raise_ist(1 << 12);
        self.maple_dma_count += 1;
    }

    /// Risposta del controller: stato del dispositivo (comando 1) o condizione
    /// attuale (comando 9). Formato dal protocollo Maple della console.
    fn maple_reply(&self, command: u32, _reci: u32) -> (u8, Vec<u8>) {
        const MFID_INPUT: u32 = 0x0100_0000;
        match command {
            1 | 2 => {
                let mut p = Vec::with_capacity(112);
                p.extend_from_slice(&MFID_INPUT.to_le_bytes());
                p.extend_from_slice(&0xFE06_0F00u32.to_le_bytes());
                p.extend_from_slice(&0u32.to_le_bytes());
                p.extend_from_slice(&0u32.to_le_bytes());
                p.push(0xFF); // area code
                p.push(0x00); // direction
                let mut name = [b' '; 30];
                let n = b"Dreamcast Controller";
                name[..n.len()].copy_from_slice(n);
                p.extend_from_slice(&name);
                let mut brand = [b' '; 60];
                let b = b"Produced By or Under License From SEGA ENTERPRISES,LTD.";
                let len = b.len().min(60);
                brand[..len].copy_from_slice(&b[..len]);
                p.extend_from_slice(&brand);
                p.extend_from_slice(&0x01AEu16.to_le_bytes());
                p.extend_from_slice(&0x01F4u16.to_le_bytes());
                (if command == 1 { 0x05 } else { 0x06 }, p)
            }
            9 => {
                let mut p = Vec::with_capacity(12);
                p.extend_from_slice(&MFID_INPUT.to_le_bytes());
                let buttons = if self.pad.connected { self.pad.buttons } else { 0 };
                // Dreamcast Maple buttons are active-low (0 = pressed, 1 = released).
                // 0xF901 masks unused bits; omitting bitwise NOT holds A+B+X+Y+START
                // and triggers the mandatory soft-reset combo.
                p.extend_from_slice(&((!buttons) | 0xF901).to_le_bytes());
                p.push(self.pad.right_trigger);
                p.push(self.pad.left_trigger);
                p.push(self.pad.joy_x);
                p.push(self.pad.joy_y);
                p.push(0x80);
                p.push(0x80);
                (0x08, p)
            }
            3 | 4 => (0x07, Vec::new()),
            _ => (0xFD, Vec::new()),
        }
    }

    /// Registra un accesso ai registri Holly, per capire come il gioco
    /// configura l'hardware.
    fn note_holly(&mut self, a: u32, write: bool, value: u32) {
        if write {
            self.stat_hw_writes += 1;
        } else {
            self.stat_hw_reads += 1;
        }
        let e = self.holly_stats.entry(a).or_insert((0, 0, false));
        e.0 += 1;
        e.1 = value;
        e.2 = write;
        if self.holly_log.len() < 200 {
            self.holly_log.push((a, write, value));
        }
    }

    fn note_access(&mut self, addr: u32, write: bool, value: u32) {
        let page = addr & 0xFFFF_F000;
        *self.unmapped.entry(page).or_insert(0) += 1;
        self.unmapped_total += 1;
        if self.unmapped_log.len() < 60 {
            self.unmapped_log.push((addr, write, value));
        }
        self.note_hw(addr, write, value);
    }

    /// Traccia compatta degli accessi hardware interessanti, con il PC che
    /// li ha fatti: serve a confrontare il boot con la console.
    fn note_hw(&mut self, addr: u32, write: bool, value: u32) {
        if !self.hw_trace {
            return;
        }
        let phys = addr & 0x1FFF_FFFF;
        let interesting = (0x005F_0000..=0x005F_FFFF).contains(&phys)
            || (0x1000_0000..=0x107F_FFFF).contains(&phys)
            || (0x0070_0000..=0x0070_FFFF).contains(&phys)
            || (0x0071_0000..=0x0071_FFFF).contains(&phys);
        if !interesting {
            return;
        }
        let key = (phys, write);
        let e = self.hw_stats.entry(key).or_insert((0, 0, 0));
        e.0 += 1;
        e.1 = value;
        e.2 = self.pc;
    }

    /// Le zone hardware note ma non ancora emulate.
    pub fn top_unmapped(&self, n: usize) -> Vec<(u32, u64)> {
        let mut v: Vec<(u32, u64)> = self.unmapped.iter().map(|(a, c)| (*a, *c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.truncate(n);
        v
    }

    /// Offset nella RAM principale, se l'indirizzo cade in una delle finestre
    /// dell'Area 3 (16 MB + 3 mirror su 64 MB, Flycast addrspace.cpp:453).
    #[inline(always)]
    fn ram_offset(a: u32) -> Option<usize> {
        let hi = a >> 26;
        if hi == 0x23 || hi == 0x2B || hi == 0x03 {
            Some((a & 0x00FF_FFFF) as usize)
        } else {
            None
        }
    }

    /// Returns true only for the side-effect-free `NOP; BRA PC; NOP` loop in RAM.
    #[inline(always)]
    pub fn idle_spin_loop_at(&self, pc: u32) -> bool {
        if pc & 1 != 0 {
            return false;
        }
        let Some(start) = Self::ram_offset(pc) else {
            return false;
        };
        if start + 6 > self.ram.len() || self.ram[start] != 0x09 || self.ram[start + 1] != 0x00 {
            return false;
        }
        self.ram[start + 2] == 0xFD
            && self.ram[start + 3] == 0xAF
            && self.ram[start + 4] == 0x09
            && self.ram[start + 5] == 0x00
    }

    #[inline]
    fn vram_offset(a: u32) -> Option<usize> {
        match a {
            // 64-bit interleaved native VRAM view (textures, CH2 DMA, direct access).
            0xA400_0000..=0xA47F_FFFF | 0x0400_0000..=0x047F_FFFF => {
                Some((a & 0x007F_FFFF) as usize)
            }
            // 32-bit de-interleaved VRAM view (framebuffer, ISP/background tags).
            0xA500_0000..=0xA57F_FFFF
            | 0xA600_0000..=0xA67F_FFFF
            | 0x0500_0000..=0x057F_FFFF => Some(vram32_offset(a)),
            _ => None,
        }
    }

    /// Area 0 physical address for P0 (0x00/0x01), P1 (0x80/0x81), and P2
    /// (0xA0/0xA1) windows only. P4 addresses such as Store Queues
    /// (0xE000_0000..=0xE3FF_FFFF) must never alias AICA/Area 0.
    #[inline]
    fn area0(a: u32) -> Option<u32> {
        match a >> 25 {
            0x00 | 0x40 | 0x50 => Some(a & 0x01FF_FFFF),
            _ => None,
        }
    }

    #[inline]
    fn aica_offset(a: u32) -> Option<usize> {
        match Self::area0(a)? {
            // Wave memory (Flycast, sb_mem.cpp: 0x00800000-0x00FFFFFF).
            0x0080_0000..=0x00FF_FFFF => Some((a & 0x001F_FFFF) as usize),
            _ => None,
        }
    }

    /// Finestra dei registri AICA (0x00700000-0x00707FFF), come in Flycast
    /// (core/hw/holly/sb_mem.cpp: "AICA- Sound Cntr. Reg.").
    #[inline]
    fn aica_reg_offset(a: u32) -> Option<usize> {
        match Self::area0(a)? {
            0x0070_0000..=0x0070_7FFF => Some((a & 0x7FFF) as usize),
            _ => None,
        }
    }

    /// Offset nella finestra dell'interfaccia G2 (0x005F7800-0x005F78FF),
    /// dove stanno i registri dei quattro canali DMA.
    #[inline]
    fn g2_offset(a: u32) -> Option<u32> {
        let phys = a & 0x1FFF_FFFF;
        crate::dc::g2::G2::contains(phys).then(|| phys - crate::dc::g2::BASE)
    }

    /// Lettura di un registro del G2. Il registro di avvio ha un trucco:
    /// con l'interrupt del DMA audio ancora in attesa restituisce 1 una
    /// volta sola (Flycast, Read_SB_ADST), cosi' un gioco che ripete lo
    /// stesso trasferimento non lo fa due volte.
    fn g2_read(&mut self, off: u32, size: u32) -> u32 {
        if size == 4 {
            if let Some((index, reg)) = crate::dc::g2::G2::split(off & !3) {
                if reg == crate::dc::g2::ST {
                    return self.g2.read_st(index, self.istnrm & (1 << (15 + index)) != 0);
                }
            }
        }
        self.g2.read(off, size)
    }

    /// Esegue il trasferimento richiesto dal registro di avvio e segnala la
    /// fine con l'interrupt del canale G2 (bit 15..=18 di SB_ISTNRM).
    fn g2_run(&mut self) {
        let Some(transfer) = self.g2.take_transfer() else {
            return;
        };
        self.g2_copy(transfer.src, transfer.dst, transfer.len);
        self.g2.complete(&transfer);
        self.raise_ist(1 << (15 + transfer.channel));
    }

    /// Copia un blocco fra le aree emulate (Flycast,
    /// WriteMemBlock_nommu_dma): sorgente e destinazione possono essere RAM
    /// di sistema, VRAM o wave memory dell'AICA.
    fn g2_copy(&mut self, src: u32, dst: u32, len: u32) {
        let mut done = 0u32;
        while done < len {
            let s = src.wrapping_add(done);
            let d = dst.wrapping_add(done);
            let remaining = (len - done) as usize;
            if let (Some(so), Some(doff)) = (Self::ram_offset(s), Self::ram_offset(d)) {
                let chunk = remaining.min(RAM_SIZE - so).min(RAM_SIZE - doff);
                self.ram.copy_within(so..so + chunk, doff);
                done += chunk as u32;
                continue;
            }
            if let (Some(so), Some(doff)) = (Self::aica_offset(s), Self::aica_offset(d)) {
                let chunk = remaining.min(AICA_SIZE - so).min(AICA_SIZE - doff);
                self.aica.copy_within(so..so + chunk, doff);
                done += chunk as u32;
                continue;
            }
            let linear_vram = |a: u32| -> Option<usize> {
                match a {
                    0xA400_0000..=0xA47F_FFFF | 0x0400_0000..=0x047F_FFFF => {
                        Some((a & 0x007F_FFFF) as usize)
                    }
                    _ => None,
                }
            };
            if let (Some(so), Some(doff)) = (linear_vram(s), linear_vram(d)) {
                let chunk = remaining.min(VRAM_SIZE - so).min(VRAM_SIZE - doff);
                self.vram.copy_within(so..so + chunk, doff);
                self.mark_vram_range_dirty(doff, chunk);
                done += chunk as u32;
                continue;
            }
            let byte = self.g2_read_byte(s);
            self.g2_write_byte(d, byte);
            done += 1;
        }
    }

    /// Copies a byte block from the disc/BIOS path into guest RAM, with a
    /// per-byte fallback for other memory-mapped destinations.
    pub fn write_ram_block(&mut self, addr: u32, data: &[u8]) {
        let mut done = 0usize;
        while done < data.len() {
            let a = addr.wrapping_add(done as u32);
            if let Some(offset) = Self::ram_offset(a) {
                let chunk = (data.len() - done).min(RAM_SIZE - offset);
                self.ram[offset..offset + chunk].copy_from_slice(&data[done..done + chunk]);
                done += chunk;
                continue;
            }
            for (index, &byte) in data[done..].iter().enumerate() {
                self.write8(a.wrapping_add(index as u32), byte);
            }
            break;
        }
    }

    #[inline]
    fn g2_vram_offset(addr: u32) -> Option<usize> {
        Self::vram_offset(addr)
    }

    fn g2_read_byte(&self, addr: u32) -> u8 {
        if let Some(o) = Self::ram_offset(addr) {
            return self.ram[o];
        }
        if let Some(o) = Self::g2_vram_offset(addr) {
            return self.vram[o];
        }
        if let Some(o) = Self::aica_offset(addr) {
            return self.aica[o];
        }
        0
    }

    fn g2_write_byte(&mut self, addr: u32, byte: u8) {
        if let Some(o) = Self::ram_offset(addr) {
            self.ram[o] = byte;
            return;
        }
        if let Some(o) = Self::g2_vram_offset(addr) {
            self.vram[o] = byte;
            self.mark_vram_dirty(o);
            return;
        }
        if let Some(o) = Self::aica_offset(addr) {
            self.aica[o] = byte;
        }
    }

    /// Scrittura nei registri AICA: applica gli effetti (reset dell'ARM7,
    /// DMA interno, interrupt verso lo SH4).
    pub fn aica_write(&mut self, off: u32, size: u32, value: u32) {
        let events = self.aica_regs.write(off, size, value);
        if events & crate::dc::aica::EV_ARM_RESET != 0 {
            self.arm_reset_pending = true;
        }
        if events & crate::dc::aica::EV_ARM_HOLD != 0 {
            self.arm_hold_pending = true;
        }
        if events & crate::dc::aica::EV_DMA != 0 {
            self.aica_internal_dma();
        }
        self.sync_aica_irq();
    }

    /// Sync AICA's SH-4 interrupt line to Holly SB_ISTEXT bit 1 (holly_SPU_IRQ).
    /// Matches Flycast (`holly_intc.h`) and bwalsh321/dc-recomp (`machine.cpp:777`).
    fn sync_aica_irq(&mut self) {
        let active = self.aica_regs.sh4_irq();
        if active && (self.istext & (1 << 1)) == 0 {
            self.aica_irq_count += 1;
        }
        if active {
            self.istext |= 1 << 1;
        } else {
            self.istext &= !(1 << 1);
        }
        self.recalc_irq();
    }

    /// Un campione audio: i timer dell'AICA avanzano e gli interrupt si
    /// aggiornano.
    pub fn tick_aica_sample(&mut self) {
        let _events = self.aica_regs.tick_sample(&self.aica);
        self.sync_aica_irq();
    }

    /// DMA interno dell'AICA (Flycast, AicaInternalDMA): trasferisce fra
    /// registri e wave memory, oppure azzera l'area indicata.
    fn aica_internal_dma(&mut self) {
        use crate::dc::aica::{DMA_ADDR_HI, DMA_ADDR_LO, DMA_CTRL, DMA_REG};
        let ctrl = self.aica_regs.raw32(DMA_CTRL);
        let dexe = ctrl & 1 != 0;
        let ddir = ctrl & (1 << 15) != 0;
        let dlg = ((ctrl >> 2) & 0x1FFF) as usize;
        let reg = self.aica_regs.raw32(DMA_REG);
        let drga = (((reg >> 2) & 0x1FFF) as usize) << 2;
        let dgate = reg & (1 << 15) != 0;
        // DMEA_hi sta nei bit 18-24 della parola (Flycast, aica.h:
        // CommonData_struct, u32 DMEA_hi:7 alla parola +0x80).
        let hi = (self.aica_regs.raw32(DMA_ADDR_HI) >> 18) & 0x7F;
        let lo = (self.aica_regs.raw32(DMA_ADDR_LO) >> 2) & 0x3FFF;
        let waddr = ((((hi << 16) | (lo << 2)) & 0x001F_FFFF) as usize);
        let len = dlg.min(self.aica.len().saturating_sub(waddr) / 4);
        if !dexe {
            return;
        }
        if dgate {
            if ddir {
                self.aica[waddr..waddr + len * 4].fill(0);
            } else {
                for index in 0..len {
                    self.aica_regs.write((drga + index * 4) as u32, 4, 0);
                }
            }
        } else {
            for index in 0..len {
                let at = waddr + index * 4;
                let source = (drga + index * 4) as u32;
                if ddir {
                    let value = self.aica_regs.read(source, 4);
                    self.aica[at..at + 4].copy_from_slice(&value.to_le_bytes());
                } else {
                    let value = u32::from_le_bytes([
                        self.aica[at],
                        self.aica[at + 1],
                        self.aica[at + 2],
                        self.aica[at + 3],
                    ]);
                    self.aica_regs.write(source, 4, value);
                }
            }
        }
        let _events = self.aica_regs.dma_done();
        self.sync_aica_irq();
    }

    /// Indice nella wave memory: un accesso non puo' uscire dal vettore.
    #[inline(always)]
    fn aica_index(&self, addr: u32, size: usize) -> usize {
        let o = (addr & 0x001F_FFFF) as usize;
        if o + size > self.aica.len() {
            self.aica.len() - size
        } else {
            o
        }
    }

    /// Lettura dal punto di vista dell'ARM7: sotto 0x00800000 c'e' la wave
    /// memory, da 0x00800000 in poi ci sono i registri AICA (Flycast,
    /// arm_mem.h).
    #[inline(always)]
    pub fn arm7_read8(&mut self, addr: u32) -> u8 {
        if self.hw_trace {
            self.note_arm7_read(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 1);
            self.aica[o]
        } else {
            self.aica_regs.read(a & 0x7FFF, 1) as u8
        }
    }

    #[inline(always)]
    pub fn arm7_read16(&mut self, addr: u32) -> u16 {
        if self.hw_trace {
            self.note_arm7_read(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 2);
            u16::from_le_bytes([self.aica[o], self.aica[o + 1]])
        } else {
            self.aica_regs.read(a & 0x7FFF, 2) as u16
        }
    }

    #[inline(always)]
    pub fn arm7_read32(&mut self, addr: u32) -> u32 {
        if self.hw_trace {
            self.note_arm7_read(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 4);
            let b = &self.aica[o..o + 4];
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        } else {
            self.aica_regs.read(a & 0x7FFF, 4)
        }
    }

    #[inline(always)]
    pub fn arm7_write8(&mut self, addr: u32, value: u8) {
        if self.hw_trace {
            self.note_arm7_write(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 1);
            self.aica[o] = value;
        } else {
            self.aica_write(a & 0x7FFF, 1, value as u32);
        }
    }

    #[inline(always)]
    pub fn arm7_write16(&mut self, addr: u32, value: u16) {
        if self.hw_trace {
            self.note_arm7_write(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 2);
            self.aica[o..o + 2].copy_from_slice(&value.to_le_bytes());
        } else {
            self.aica_write(a & 0x7FFF, 2, value as u32);
        }
    }

    #[inline(always)]
    pub fn arm7_write32(&mut self, addr: u32, value: u32) {
        if self.hw_trace {
            self.note_arm7_write(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 4);
            self.aica[o..o + 4].copy_from_slice(&value.to_le_bytes());
        } else {
            self.aica_write(a & 0x7FFF, 4, value);
        }
    }

    /// Conta gli indirizzi letti dall'ARM7: dicono cosa aspetta il
    /// programma del suono (diagnostica, con la traccia hardware).
    #[inline]
    fn note_arm7_read(&mut self, addr: u32) {
        if !self.hw_trace {
            return;
        }
        if self.arm7_reads.len() < 4096 || self.arm7_reads.contains_key(&addr) {
            *self.arm7_reads.entry(addr).or_insert(0) += 1;
        }
    }

    /// Conta gli indirizzi scritti dall'ARM7.
    #[inline]
    fn note_arm7_write(&mut self, addr: u32) {
        if !self.hw_trace {
            return;
        }
        if self.arm7_writes.len() < 4096 || self.arm7_writes.contains_key(&addr) {
            *self.arm7_writes.entry(addr).or_insert(0) += 1;
        }
    }

    /// Resolve the P4 virtual address and its physical alias to one CCN slot.
    #[inline]
    fn ccn_key(addr: u32) -> Option<u32> {
        (((addr & !3) & 0x1FFF_FFFF) == CCN_INTEVT_PHYSICAL).then_some(CCN_INTEVT_PHYSICAL)
    }

    #[inline]
    fn ccn_read(&self, addr: u32) -> Option<u32> {
        let key = Self::ccn_key(addr)?;
        Some(self.regs.get(&key).copied().unwrap_or(0))
    }

    /// Store INTEVT through its one physical register slot, applying the SH-4
    /// register mask used by the CCN mapping.
    #[inline]
    fn ccn_write(&mut self, addr: u32, value: u32, mask: u32, shift: u32) -> bool {
        let Some(key) = Self::ccn_key(addr) else {
            return false;
        };
        let current = self.regs.get(&key).copied().unwrap_or(0);
        let shifted_mask = mask << shift;
        let next = (current & !shifted_mask) | ((value << shift) & shifted_mask);
        self.regs.insert(key, next & CCN_INTEVT_MASK);
        true
    }

    /// The bus-backed value used for CPU status and guest-visible P4 reads.
    pub fn ccn_intevt(&self) -> u32 {
        self.regs.get(&CCN_INTEVT_PHYSICAL).copied().unwrap_or(0)
    }

    #[inline]
    fn is_oc_address_array(addr: u32) -> bool {
        (0xF400_0000..=0xF400_3FFF).contains(&addr)
    }

    #[inline]
    fn is_store_queue(addr: u32) -> bool {
        (0xE000_0000..=0xE3FF_FFFF).contains(&addr)
    }

    #[inline]
    fn qacr_read(&self, addr: u32) -> Option<u32> {
        match addr & 0x1FFF_FFFC {
            0x1F00_0038 => Some(self.qacr0),
            0x1F00_003C => Some(self.qacr1),
            _ => None,
        }
    }

    #[inline]
    fn qacr_write(&mut self, addr: u32, value: u32) -> bool {
        match addr & 0x1FFF_FFFC {
            0x1F00_0038 => {
                self.qacr0 = value & 0x1C;
                true
            }
            0x1F00_003C => {
                self.qacr1 = value & 0x1C;
                true
            }
            _ => false,
        }
    }

    /// Flush one 32-byte SH-4 Store Queue burst on `PREF @Rn`.
    /// Derived from flyinghead/flycast (`core/hw/sh4/storeq.cpp`, `ccn.cpp`, GPL-2.0).
    pub fn pref(&mut self, addr: u32) {
        if (addr & 0xFC00_0000) != 0xE000_0000 {
            return;
        }
        let idx = ((addr >> 5) & 1) as usize;
        let qacr = if idx == 0 { self.qacr0 } else { self.qacr1 };
        let area = (qacr >> 2) & 7;
        let dst = (area << 26) | (addr & 0x03FF_FFE0);
        let mut packet = [0u8; 32];
        packet.copy_from_slice(&self.sq[idx * 32..(idx + 1) * 32]);
        self.sq_flush_count += 1;
        match area {
            3 => {
                let base = (dst & 0x00FF_FFFF) as usize;
                for (i, &b) in packet.iter().enumerate() {
                    self.ram[(base + i) & (RAM_SIZE - 1)] = b;
                }
            }
            4 => {
                let sub = dst & 0x0180_0000;
                if sub == 0x0000_0000 {
                    self.submit_ta_packet(dst & 0x01FF_FFE0, packet);
                } else if sub == 0x0080_0000 {
                    self.yuv_push_packet(&packet);
                } else if sub == 0x0100_0000 {
                    let base = (dst & 0x007F_FFE0) as usize;
                    for (i, &b) in packet.iter().enumerate() {
                        self.vram[(base + i) & (VRAM_SIZE - 1)] = b;
                    }
                    self.mark_vram_range_dirty(base, 32);
                    self.ta_tex_bytes += 32;
                } else if sub == 0x0180_0000 {
                    for i in 0..8u32 {
                        let word = u32::from_le_bytes(
                            packet[(i as usize) * 4..(i as usize) * 4 + 4]
                                .try_into()
                                .unwrap(),
                        );
                        let off = vram32_offset(dst.wrapping_add(i * 4));
                        self.vram[off..off + 4].copy_from_slice(&word.to_le_bytes());
                        self.mark_vram_range_dirty(off, 4);
                    }
                }
            }
            1 => {
                if (dst & 0x0100_0000) == 0 {
                    let base = (dst & 0x007F_FFE0) as usize;
                    for (i, &b) in packet.iter().enumerate() {
                        self.vram[(base + i) & (VRAM_SIZE - 1)] = b;
                    }
                    self.mark_vram_range_dirty(base, 32);
                } else {
                    for i in 0..8u32 {
                        let word = u32::from_le_bytes(
                            packet[(i as usize) * 4..(i as usize) * 4 + 4]
                                .try_into()
                                .unwrap(),
                        );
                        let off = vram32_offset(dst.wrapping_add(i * 4));
                        self.vram[off..off + 4].copy_from_slice(&word.to_le_bytes());
                        self.mark_vram_range_dirty(off, 4);
                    }
                }
            }
            _ => {
                for i in 0..8u32 {
                    let word = u32::from_le_bytes(
                        packet[(i as usize) * 4..(i as usize) * 4 + 4]
                            .try_into()
                            .unwrap(),
                    );
                    self.write32(dst.wrapping_add(i * 4), word);
                }
            }
        }
    }

    /// SH-4 TMU clock prescaler shift on 200 MHz CPU cycles (50 MHz Pphi).
    /// Derived from flyinghead/flycast (`core/hw/sh4/modules/tmu.cpp`, GPL-2.0).
    #[inline]
    fn tmu_shift(&self, ch: usize) -> u32 {
        match self.tmu_tcr[ch] & 7 {
            0 => 4,
            1 => 6,
            2 => 8,
            3 => 10,
            4 => 12,
            _ => 4,
        }
    }

    fn tick_tmu(&mut self, steps: u64) {
        for ch in 0..3 {
            if (self.tmu_tstr & (1 << ch)) == 0 {
                continue;
            }
            let shift = self.tmu_shift(ch);
            self.tmu_frac[ch] += steps;
            let ticks = self.tmu_frac[ch] >> shift;
            self.tmu_frac[ch] &= (1u64 << shift) - 1;
            if ticks == 0 {
                continue;
            }
            if (self.tmu_tcnt[ch] as u64) >= ticks {
                self.tmu_tcnt[ch] -= ticks as u32;
            } else {
                self.tmu_tcr[ch] |= 0x0100; // UNF
                let rem = ticks - (self.tmu_tcnt[ch] as u64) - 1;
                let period = (self.tmu_tcor[ch] as u64) + 1;
                self.tmu_tcnt[ch] = self.tmu_tcor[ch].wrapping_sub((rem % period) as u32);
            }
        }
    }

    /// Fast check for whether either Holly or any SH-4 TMU channel has a
    /// pending unmasked interrupt source (used by intra-function AOT loops).
    #[inline(always)]
    pub fn irq_pending(&self) -> bool {
        self.irq_level != 0
            || (self.tmu_tcr[0] & 0x0120) == 0x0120
            || (self.tmu_tcr[1] & 0x0120) == 0x0120
            || (self.tmu_tcr[2] & 0x0120) == 0x0120
    }

    /// Highest-priority pending TMU interrupt, as encoded by SH-4 IPRA.
    /// This is a CPU event and does not use Holly's SB_ISTNRM source bits.
    #[inline(always)]
    pub fn tmu_interrupt(&self) -> Option<(u32, u8)> {
        if (self.tmu_tcr[0] & 0x0120) != 0x0120
            && (self.tmu_tcr[1] & 0x0120) != 0x0120
            && (self.tmu_tcr[2] & 0x0120) != 0x0120
        {
            return None;
        }
        self.tmu_interrupt_slow()
    }

    #[cold]
    #[inline(never)]
    fn tmu_interrupt_slow(&self) -> Option<(u32, u8)> {
        let ipra = self.register_value(0xFFD0_0004);
        (0..3)
            .filter_map(|ch| {
                let tcr = self.tmu_tcr[ch];
                if tcr & 0x0120 != 0x0120 {
                    return None;
                }
                let shift = 12 - ch * 4;
                let level = ((ipra >> shift) & 0xF) as u8;
                (level != 0).then_some((0x400 + ch as u32 * 0x20, level))
            })
            .max_by_key(|(_, level)| *level)
    }

    #[inline]
    fn tmu_read(&self, reg_phys: u32) -> Option<u32> {
        let v = match reg_phys {
            0x1FD8_0000 => self.tmu_tocr as u32,
            0x1FD8_0004 => self.tmu_tstr as u32,
            0x1FD8_0008 => self.tmu_tcor[0],
            0x1FD8_000C => self.tmu_tcnt[0],
            0x1FD8_0010 => self.tmu_tcr[0] as u32,
            0x1FD8_0014 => self.tmu_tcor[1],
            0x1FD8_0018 => self.tmu_tcnt[1],
            0x1FD8_001C => self.tmu_tcr[1] as u32,
            0x1FD8_0020 => self.tmu_tcor[2],
            0x1FD8_0024 => self.tmu_tcnt[2],
            0x1FD8_0028 => self.tmu_tcr[2] as u32,
            0x1FD8_002C => 0, // TCPR2 (unused on Dreamcast)
            _ => return None,
        };
        Some(v)
    }

    #[inline]
    fn tmu_write(&mut self, reg_phys: u32, v: u32) -> bool {
        match reg_phys {
            0x1FD8_0000 => self.tmu_tocr = (v as u8) & 1,
            0x1FD8_0004 => self.tmu_tstr = (v as u8) & 7,
            0x1FD8_0008 => self.tmu_tcor[0] = v,
            0x1FD8_0014 => self.tmu_tcor[1] = v,
            0x1FD8_0020 => self.tmu_tcor[2] = v,
            0x1FD8_000C => {
                self.tmu_tcnt[0] = v;
                self.tmu_frac[0] = 0;
            }
            0x1FD8_0018 => {
                self.tmu_tcnt[1] = v;
                self.tmu_frac[1] = 0;
            }
            0x1FD8_0024 => {
                self.tmu_tcnt[2] = v;
                self.tmu_frac[2] = 0;
            }
            0x1FD8_0010 => self.tmu_write_tcr(0, v, 0x013F),
            0x1FD8_001C => self.tmu_write_tcr(1, v, 0x013F),
            0x1FD8_0028 => self.tmu_write_tcr(2, v, 0x03FF),
            0x1FD8_002C => {} // TCPR2 (unused on Dreamcast)
            _ => return false,
        }
        true
    }

    #[inline]
    fn tmu_write_tcr(&mut self, ch: usize, value: u32, writable_mask: u16) {
        const UNF: u16 = 0x0100;
        let value = value as u16;
        let unf = self.tmu_tcr[ch] & value & UNF;
        self.tmu_tcr[ch] = (value & writable_mask & !UNF) | unf;
    }

    /// Initialize the PVR2 YUV420 -> YUV422 macroblock converter.
    /// Derived from flyinghead/flycast (`core/hw/pvr/pvr_mem.cpp`, GPL-2.0).
    fn yuv_init(&mut self) {
        self.yuv_x_curr = 0;
        self.yuv_y_curr = 0;
        self.yuv_index = 0;
        self.yuv_tex_cnt = 0;
        self.yuv_dest = (self.yuv_tex_base as usize) & (VRAM_SIZE - 1);
        let u_size = (self.yuv_tex_ctrl & 0x3F) as usize;
        let v_size = ((self.yuv_tex_ctrl >> 8) & 0x3F) as usize;
        self.yuv_blockcount = ((u_size + 1) * (v_size + 1)) as u32;
        self.yuv_x_size = (u_size + 1) * 16;
        self.yuv_y_size = (v_size + 1) * 16;
    }

    fn yuv_block8x8(&mut self, data: &[u8; 384], uv_base: usize, y_base: usize, out_base: usize) {
        let stride = self.yuv_x_size * 2;
        let mut uv_idx = uv_base;
        let mut y_idx = y_base;
        for row in 0..4 {
            let mut l0 = out_base + row * 2 * stride;
            let mut l1 = l0 + stride;
            for _ in 0..4 {
                let u = data[uv_idx];
                let v = data[uv_idx + 64];
                let y00 = data[y_idx];
                let y01 = data[y_idx + 1];
                let y10 = data[y_idx + 8];
                let y11 = data[y_idx + 9];

                self.vram[l0 & (VRAM_SIZE - 1)] = u;
                self.vram[(l0 + 1) & (VRAM_SIZE - 1)] = y00;
                self.vram[(l0 + 2) & (VRAM_SIZE - 1)] = v;
                self.vram[(l0 + 3) & (VRAM_SIZE - 1)] = y01;

                self.vram[l1 & (VRAM_SIZE - 1)] = u;
                self.vram[(l1 + 1) & (VRAM_SIZE - 1)] = y10;
                self.vram[(l1 + 2) & (VRAM_SIZE - 1)] = v;
                self.vram[(l1 + 3) & (VRAM_SIZE - 1)] = y11;

                uv_idx += 1;
                y_idx += 2;
                l0 += 4;
                l1 += 4;
            }
            uv_idx += 4;
            y_idx += 8;
        }
    }

    fn yuv_convert_macroblock(&mut self, data: &[u8; 384]) {
        self.yuv_tex_cnt = self.yuv_tex_cnt.wrapping_add(1);
        let dest = self.yuv_dest;
        let x_size = self.yuv_x_size;
        self.yuv_block8x8(data, 0, 128, dest);
        self.yuv_block8x8(data, 4, 192, dest + 16);
        self.yuv_block8x8(data, 32, 256, dest + x_size * 16);
        self.yuv_block8x8(data, 36, 320, dest + x_size * 16 + 16);
        self.mark_vram_range_dirty(dest, 16 * x_size * 2);

        self.yuv_dest = (self.yuv_dest + 32) & (VRAM_SIZE - 1);
        self.yuv_x_curr += 16;
        if self.yuv_x_curr >= self.yuv_x_size {
            self.yuv_dest = (self.yuv_dest + 15 * self.yuv_x_size * 2) & (VRAM_SIZE - 1);
            self.yuv_x_curr = 0;
            self.yuv_y_curr += 16;
            if self.yuv_y_curr >= self.yuv_y_size {
                self.yuv_y_curr = 0;
            }
        }
        if self.yuv_tex_cnt == self.yuv_blockcount {
            self.raise_ist(1 << 6); // holly_YUV_DMA
        }
    }

    fn yuv_push_packet(&mut self, packet: &[u8; 32]) {
        if self.yuv_blockcount == 0 {
            return;
        }
        if self.yuv_tex_cnt == self.yuv_blockcount {
            self.yuv_init();
        }
        if (self.yuv_tex_ctrl & (1 << 24)) != 0 {
            // yuv_form == 1 (512-byte YUV422 macroblock) not supported.
            self.yuv_unsupported_packets = self.yuv_unsupported_packets.wrapping_add(1);
            if self.yuv_unsupported_packets == 1 {
                eprintln!("unsupported PVR YUV422 conversion: 512-byte macroblocks are not implemented");
            }
            return;
        }
        let off = self.yuv_index * 32;
        self.yuv_buf[off..off + 32].copy_from_slice(packet);
        self.yuv_index += 1;
        if self.yuv_index == 12 {
            let mut block = [0u8; 384];
            block.copy_from_slice(&self.yuv_buf[..384]);
            self.yuv_index = 0;
            self.yuv_convert_macroblock(&block);
        }
    }

    #[inline]
    fn rtc_read(&self, phys: u32) -> Option<u32> {
        if !(0x0071_0000..=0x0071_000F).contains(&phys) {
            return None;
        }
        let v = match phys & !3 {
            0x0071_0000 => (self.rtc_secs >> 16) & 0xFFFF,
            0x0071_0004 => self.rtc_secs & 0xFFFF,
            0x0071_0008 => self.rtc_write_enable & 1,
            _ => 0,
        };
        Some(v)
    }

    #[inline]
    fn rtc_write(&mut self, phys: u32, value: u32) -> bool {
        if !(0x0071_0000..=0x0071_000F).contains(&phys) {
            return false;
        }
        match phys & !3 {
            0x0071_0000 if self.rtc_write_enable & 1 != 0 => {
                self.rtc_secs = (self.rtc_secs & 0x0000_FFFF) | ((value & 0xFFFF) << 16);
            }
            0x0071_0004 if self.rtc_write_enable & 1 != 0 => {
                self.rtc_secs = (self.rtc_secs & 0xFFFF_0000) | (value & 0xFFFF);
            }
            0x0071_0008 => {
                self.rtc_write_enable = value & 1;
            }
            _ => {}
        }
        true
    }

    #[inline(always)]
    pub fn read8(&mut self, addr: u32) -> u8 {
        if let Some(o) = Self::ram_offset(addr) {
            return self.ram[o];
        }
        self.read8_slow(addr)
    }

    #[cold]
    #[inline(never)]
    fn read8_slow(&mut self, addr: u32) -> u8 {
        let a = addr & 0xFFFF_FFFF;
        if Self::is_oc_address_array(a) {
            return 0;
        }
        if Self::is_store_queue(a) {
            return self.sq[(a & 0x3F) as usize];
        }
        if let Some(o) = Self::vram_offset(a) {
            return self.vram[o];
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            let v = self.aica_regs.read(o as u32, 1) as u8;
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(o) = Self::aica_offset(a) {
            let v = self.aica[o];
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(off) = Self::g2_offset(a) {
            let v = self.g2_read(off, 1) as u8;
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(value) = self.ccn_read(a) {
            return (value >> ((a & 3) * 8)) as u8;
        }
        let phys = a & 0x1FFF_FFFF;
        if let Some(v) = self.tmu_read(phys & !3) {
            let b = (v >> ((phys & 3) * 8)) as u8;
            self.note_hw(a, false, b as u32);
            return b;
        }
        if let Some(v) = self.rtc_read(phys) {
            let b = (v >> ((phys & 3) * 8)) as u8;
            self.note_hw(a, false, b as u32);
            return b;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            let v = self.ata.read8(phys);
            self.note_hw(a, false, v as u32);
            return v;
        }
        self.note_access(a, false, 0);
        (self.regs.get(&(a & !3)).copied().unwrap_or(0) >> ((a & 3) * 8)) as u8
    }

    #[inline(always)]
    pub fn read16(&mut self, addr: u32) -> u16 {
        let a = addr & !1;
        if let Some(o) = Self::ram_offset(a) {
            return u16::from_le_bytes([self.ram[o], self.ram[o + 1]]);
        }
        self.read16_slow(a)
    }

    #[cold]
    #[inline(never)]
    fn read16_slow(&mut self, a: u32) -> u16 {
        if Self::is_oc_address_array(a) {
            return 0;
        }
        if Self::is_store_queue(a) {
            let o = (a & 0x3E) as usize;
            return u16::from_le_bytes([self.sq[o], self.sq[o + 1]]);
        }
        if let Some(o) = Self::vram_offset(a) {
            return u16::from_le_bytes([self.vram[o], self.vram[o + 1]]);
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            let v = self.aica_regs.read(o as u32, 2) as u16;
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(o) = Self::aica_offset(a) {
            let v = u16::from_le_bytes([self.aica[o], self.aica[o + 1]]);
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(off) = Self::g2_offset(a) {
            let v = self.g2_read(off, 2) as u16;
            self.note_hw(a, false, v as u32);
            return v;
        }
        if let Some(value) = self.ccn_read(a) {
            return (value >> ((a & 2) * 8)) as u16;
        }
        let phys = a & 0x1FFF_FFFF;
        if let Some(v) = self.tmu_read(phys & !3) {
            let w = (v >> ((phys & 2) * 8)) as u16;
            self.note_hw(a, false, w as u32);
            return w;
        }
        if let Some(v) = self.rtc_read(phys) {
            let w = (v >> ((phys & 2) * 8)) as u16;
            self.note_hw(a, false, w as u32);
            return w;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            let v = self.ata.read16(phys);
            self.note_hw(a, false, v as u32);
            return v;
        }
        self.note_access(a, false, 0);
        (self.regs.get(&(a & !3)).copied().unwrap_or(0) >> ((a & 2) * 8)) as u16
    }

    #[inline(always)]
    pub fn read32(&mut self, addr: u32) -> u32 {
        let a = addr & !3;
        if let Some(o) = Self::ram_offset(a) {
            let b = &self.ram[o..o + 4];
            return u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }
        self.read32_slow(a)
    }

    #[cold]
    #[inline(never)]
    fn read32_slow(&mut self, a: u32) -> u32 {
        if Self::is_oc_address_array(a) {
            return 0;
        }
        if Self::is_store_queue(a) {
            let o = (a & 0x3C) as usize;
            return u32::from_le_bytes([self.sq[o], self.sq[o + 1], self.sq[o + 2], self.sq[o + 3]]);
        }
        if let Some(v) = self.qacr_read(a) {
            return v;
        }
        if let Some(o) = Self::vram_offset(a) {
            return u32::from_le_bytes([self.vram[o], self.vram[o + 1], self.vram[o + 2], self.vram[o + 3]]);
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            let v = self.aica_regs.read(o as u32, 4);
            self.note_hw(a, false, v);
            return v;
        }
        if let Some(o) = Self::aica_offset(a) {
            let v = u32::from_le_bytes([self.aica[o], self.aica[o + 1], self.aica[o + 2], self.aica[o + 3]]);
            self.note_hw(a, false, v);
            return v;
        }
        if let Some(off) = Self::g2_offset(a) {
            let v = self.g2_read(off, 4);
            self.note_hw(a, false, v);
            return v;
        }
        let phys = a & 0x1FFF_FFFF;
        if let Some(v) = self.rtc_read(phys) {
            self.note_hw(a, false, v);
            return v;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            let v = self.ata.read32(phys);
            self.note_hw(a, false, v);
            return v;
        }
        if let Some(v) = self.tmu_read(phys) {
            self.note_hw(a, false, v);
            return v;
        }
        if let Some(value) = self.ccn_read(a) {
            return value;
        }
        match phys {
            0x005F_8148 => {
                self.note_hw(a, false, self.yuv_tex_base);
                return self.yuv_tex_base;
            }
            0x005F_814C => {
                self.note_hw(a, false, self.yuv_tex_ctrl);
                return self.yuv_tex_ctrl;
            }
            0x005F_8150 => {
                self.note_hw(a, false, self.yuv_tex_cnt);
                return self.yuv_tex_cnt;
            }
            _ => {}
        }
        // PowerVR2: identificativo e revisione del chip. Il gioco li legge
        // all'avvio (0x8C1A8376) e considera valida solo una GPU con ID >= 17;
        // senza, resta nello stato 5 e non arriva al menu. Valori come nel
        // riferimento dcrecomp (include/hal/dc_hardware.c), non inventati.
        if phys == 0x005F_8000 {
            self.note_hw(a, false, 0x17FD_11DB);
            return 0x17FD_11DB;
        }
        if phys == 0x005F_8004 {
            self.note_hw(a, false, 0x11);
            return 0x0000_0011;
        }
        // SPG_STATUS (0x005F809C) e SYNC_STAT (0xA05F810C): riga di scansione
        // nei 10 bit bassi, parita' del campo e stato di blanking. Il gioco
        // aspetta qui il cambio di riga per sincronizzarsi sui frame.
        if phys == 0x005F_809C || phys == 0x005F_810C {
            // In polling la riga non cambierebbe da sola: su hardware il guest
            // brucia un frame di cicli aspettando, qui si avanza il clock video
            // di una riga per lettura. La sequenza di righe vista dal guest
            // resta identica, ma il conteggio istruzioni non si trascina (come
            // le idle_wait dichiarate in dc-recomp).
            let idx = usize::from(phys == 0x005F_810C);
            self.poll_step(idx);
            let s = self.video.status();
            self.note_hw(a, false, s);
            return s;
        }
        // SB_SBREV: revisione del system bus. La console su cui gira il gioco
        // è una revisione recente (>= 10): la versione 11 fa saltare la
        // ri-inizializzazione video per i bus vecchi.
        if phys == 0x005F_689C {
            self.note_hw(a, false, 0x0B);
            return 0x0B;
        }
        // Il guest aspetta un interrupt (di solito il vertical blank) in
        // polling: se non c'e' niente in attesa si avanza il clock video di una
        // riga per lettura, come per SPG_STATUS.
        if phys == 0x005F_6900
            && self.istnrm_cleared != 0
            && (self.istnrm & self.istnrm_cleared) == 0
        {
            self.poll_step(2);
        }
        if let Some(v) = self.holly_int_read(phys) {
            self.note_hw(a, false, v);
            return v;
        }
        // Spazio libero nella FIFO della TA (in byte); il gioco lo interroga
        // prima di accodare comandi.
        if phys == 0x005F_6880 {
            self.note_hw(a, false, 0x2000);
            return 0x2000;
        }
        // SB_FFST: stato delle FIFO del G2. Bit 0 = richiesta di trasferimento
        // dell'AICA: 0 significa FIFO vuota (Sega PCW 8.4.1). L'oracolo
        // Flycast restituisce sempre 0: con 1 il gioco resta fermo in attesa
        // che una FIFO che non emuliamo si svuoti.
        if phys == 0x005F_688C {
            self.note_hw(a, false, 0x0);
            return 0x0;
        }
        if phys & 0x1FFF_0000 == 0x005F_0000 {
            self.note_holly(a, false, 0);
        }
        self.note_access(a, false, 0);
        self.regs.get(&a).copied().unwrap_or(0)
    }

    #[inline(always)]
    pub fn write8(&mut self, addr: u32, v: u8) {
        if let Some(o) = Self::ram_offset(addr) {
            self.ram[o] = v;
            return;
        }
        self.write8_slow(addr, v);
    }

    #[cold]
    #[inline(never)]
    fn write8_slow(&mut self, addr: u32, v: u8) {
        let a = addr & 0xFFFF_FFFF;
        if Self::is_oc_address_array(a) {
            return;
        }
        if Self::is_store_queue(a) {
            self.sq[(a & 0x3F) as usize] = v;
            return;
        }
        if let Some(o) = Self::vram_offset(a) {
            self.vram[o] = v;
            self.mark_vram_dirty(o);
            return;
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            self.aica_write(o as u32, 1, v as u32);
            self.note_hw(a, true, v as u32);
            return;
        }
        if let Some(o) = Self::aica_offset(a) {
            self.aica[o] = v;
            self.note_hw(a, true, v as u32);
            return;
        }
        if let Some(off) = Self::g2_offset(a) {
            self.g2.write(off, 1, v as u32);
            self.note_hw(a, true, v as u32);
            self.g2_run();
            return;
        }
        if self.ccn_write(a, v as u32, 0xFF, (a & 3) * 8) {
            return;
        }
        let phys = a & 0x1FFF_FFFF;
        let reg_phys = phys & !3;
        if let Some(cur) = self.tmu_read(reg_phys) {
            let shift = (phys & 3) * 8;
            let next = (cur & !(0xFFu32 << shift)) | ((v as u32) << shift);
            self.tmu_write(reg_phys, next);
            self.note_hw(a, true, v as u32);
            return;
        }
        if self.rtc_write(phys, (v as u32) << ((phys & 3) * 8)) {
            self.note_hw(a, true, v as u32);
            return;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            self.ata.write8(phys, v);
            self.note_hw(a, true, v as u32);
            return;
        }
        self.note_access(a, true, v as u32);
        let base = a & !3;
        let cur = self.regs.get(&base).copied().unwrap_or(0);
        let shift = (a & 3) * 8;
        let mask = !(0xFFu32 << shift);
        self.regs.insert(base, (cur & mask) | ((v as u32) << shift));
        if (0x005F_9000..0x005F_A000).contains(&phys) {
            self.pal_gen = self.pal_gen.wrapping_add(1);
        }
        self.note_spg_write(a);
        self.maple_write(base);
    }

    #[inline(always)]
    pub fn write16(&mut self, addr: u32, v: u16) {
        let a = addr & !1;
        if let Some(o) = Self::ram_offset(a) {
            self.ram[o..o + 2].copy_from_slice(&v.to_le_bytes());
            return;
        }
        self.write16_slow(a, v);
    }

    #[cold]
    #[inline(never)]
    fn write16_slow(&mut self, a: u32, v: u16) {
        if Self::is_oc_address_array(a) {
            return;
        }
        if Self::is_store_queue(a) {
            let o = (a & 0x3E) as usize;
            self.sq[o..o + 2].copy_from_slice(&v.to_le_bytes());
            return;
        }
        if let Some(o) = Self::vram_offset(a) {
            self.vram[o..o + 2].copy_from_slice(&v.to_le_bytes());
            self.mark_vram_range_dirty(o, 2);
            return;
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            self.aica_write(o as u32, 2, v as u32);
            self.note_hw(a, true, v as u32);
            return;
        }
        if let Some(o) = Self::aica_offset(a) {
            self.aica[o..o + 2].copy_from_slice(&v.to_le_bytes());
            self.note_hw(a, true, v as u32);
            return;
        }
        if let Some(off) = Self::g2_offset(a) {
            self.g2.write(off, 2, v as u32);
            self.note_hw(a, true, v as u32);
            self.g2_run();
            return;
        }
        if self.ccn_write(a, v as u32, 0xFFFF, (a & 2) * 8) {
            return;
        }
        let phys = a & 0x1FFF_FFFF;
        let reg_phys = phys & !3;
        if let Some(cur) = self.tmu_read(reg_phys) {
            let shift = (phys & 2) * 8;
            let next = (cur & !(0xFFFFu32 << shift)) | ((v as u32) << shift);
            self.tmu_write(reg_phys, next);
            self.note_hw(a, true, v as u32);
            return;
        }
        if self.rtc_write(phys, (v as u32) << ((phys & 2) * 8)) {
            self.note_hw(a, true, v as u32);
            return;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            self.ata.write16(phys, v);
            self.note_hw(a, true, v as u32);
            return;
        }
        self.note_access(a, true, v as u32);
        let base = a & !3;
        let cur = self.regs.get(&base).copied().unwrap_or(0);
        let shift = (a & 2) * 8;
        let mask = !(0xFFFFu32 << shift);
        self.regs.insert(base, (cur & mask) | ((v as u32) << shift));
        if (0x005F_9000..0x005F_A000).contains(&phys) {
            self.pal_gen = self.pal_gen.wrapping_add(1);
        }
        if (a & 0x1FFF_0000) == 0x005F_0000 && self.pvr_writes.len() < 200 {
            self.pvr_writes.push((a, v as u32));
        }
        self.note_spg_write(a);
        self.maple_write(base);
    }

    #[inline(always)]
    pub fn write32(&mut self, addr: u32, v: u32) {
        let a = addr & !3;
        if let Some(o) = Self::ram_offset(a) {
            self.ram[o..o + 4].copy_from_slice(&v.to_le_bytes());
            return;
        }
        self.write32_slow(a, v);
    }

    #[cold]
    #[inline(never)]
    fn write32_slow(&mut self, a: u32, v: u32) {
        if Self::is_oc_address_array(a) {
            return;
        }
        if Self::is_store_queue(a) {
            let o = (a & 0x3C) as usize;
            self.sq[o..o + 4].copy_from_slice(&v.to_le_bytes());
            return;
        }
        if self.qacr_write(a, v) {
            return;
        }
        if let Some(o) = Self::vram_offset(a) {
            self.vram[o..o + 4].copy_from_slice(&v.to_le_bytes());
            self.mark_vram_range_dirty(o, 4);
            return;
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            self.aica_write(o as u32, 4, v);
            self.note_hw(a, true, v);
            return;
        }
        if let Some(o) = Self::aica_offset(a) {
            self.aica[o..o + 4].copy_from_slice(&v.to_le_bytes());
            self.note_hw(a, true, v);
            return;
        }
        if let Some(off) = Self::g2_offset(a) {
            self.g2.write(off, 4, v);
            self.note_hw(a, true, v);
            self.g2_run();
            return;
        }
        let phys = a & 0x1FFF_FFFF;
        if self.tmu_write(phys, v) {
            self.note_hw(a, true, v);
            return;
        }
        if self.rtc_write(phys, v) {
            self.note_hw(a, true, v);
            return;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            self.ata.write32(phys, v);
            self.note_hw(a, true, v);
            return;
        }
        if self.dma_setup_trace_remaining != 0
            && self.ta_dma_count >= 3
            && (matches!(a, DMAC_SAR2 | DMAC_DMATCR2 | DMAC_CHCR2 | DMAC_DMAOR)
                || matches!(phys, 0x005F_6800 | 0x005F_6804 | 0x005F_6808))
        {
            eprintln!("C2 setup pc={:08x} addr={a:08x} value={v:08x}", self.pc);
            self.dma_setup_trace_remaining -= 1;
        }
        // TA_LIST_INIT and TA_LIST_CONT start a fresh registration context.
        // SOFTRESET clears it without acknowledging pending Holly interrupts.
        match phys {
            0x005F_8144 if v & 0x8000_0000 != 0 => {
                self.ta_state = TaState::Active { list: None, vertex_64: false, skip_next: false };
                let isp_base = self.pvr_reg(0x005F_8128) & 0x00FF_FFFC;
                self.ta_current_isp_base = isp_base;
                self.ta_streams.entry(isp_base).or_default().clear();
            }
            0x005F_8160 => {
                self.ta_state = TaState::Active { list: None, vertex_64: false, skip_next: false };
            }
            0x005F_8008 if v & 1 != 0 => self.ta_state = TaState::Disabled,
            _ => {}
        }
        if phys == 0x005F_8014 {
            if self.dma_trace { eprintln!("STARTRENDER pc={:08x} value={v:08x}", self.pc); }
            self.startrender_write = Some(v);
            let param_base = self.pvr_reg(0x005F_8020) & 0x00FF_FFFC;
            let packets = self
                .ta_streams
                .get(&param_base)
                .cloned()
                .or_else(|| (self.ta_streams.len() == 1).then(|| self.ta_streams.values().next().cloned()).flatten())
                .unwrap_or_default();
            self.last_render_packets.clone_from(&packets);
            if self.gpu_scene_only {
                let scene_id = self.render_count + 1;
                let scene = crate::dc::pvr2_ta::extract_scene(self, &packets, scene_id);
                self.last_render_stats = scene.stats;
                self.last_ta_scene = Some(scene);
            } else {
                let stats = crate::dc::pvr2_ta::render_frame(self, &packets);
                self.last_render_stats = stats;
            }
            self.render_count += 1;
            // Writing STARTRENDER schedules Holly normal bits 0, 1, 2
            // (RENDER_DONE_vd | RENDER_DONE_isp | RENDER_DONE), matching
            // Flycast (core/hw/pvr/pvr_regs.cpp, spg.cpp, holly_intc.h) and
            // phobos665/dream-recomp (docs/runtime-pvr.md).
            self.render_done_pending = true;
        }
        if self.ccn_write(a, v, u32::MAX, 0) {
            return;
        }
        if phys & 0x1FFF_0000 == 0x005F_0000 {
            self.note_holly(a, true, v);
        }
        if self.holly_int_write(phys, v) {
            self.note_hw(a, true, v);
            return;
        }
        if matches!(phys, 0x005F_8148 | 0x005F_814C) {
            self.note_holly(a, true, v);
            self.note_hw(a, true, v);
            self.regs.insert(a, v);
            if self.pvr_writes.len() < 200 {
                self.pvr_writes.push((a, v));
            }
            if phys == 0x005F_8148 {
                self.yuv_tex_base = v;
                self.yuv_init();
            } else {
                self.yuv_tex_ctrl = v;
                if self.yuv_tex_cnt == 0 && self.yuv_index == 0 {
                    self.yuv_init();
                }
            }
            return;
        }
        self.note_access(a, true, v);
        self.regs.insert(a, v);
        if (0x005F_9000..0x005F_A000).contains(&phys) {
            self.pal_gen = self.pal_gen.wrapping_add(1);
        }
        if phys & 0x1FFF_0000 == 0x005F_0000 && self.pvr_writes.len() < 200 {
            self.pvr_writes.push((a, v));
        }
        self.note_spg_write(a);
        if phys == 0x005F_6808 {
            if v & 1 != 0 {
                self.start_ta_dma_ch2();
            } else if self.dma_trace {
                eprintln!("C2 non-start pc={:08x} value={v:08x}", self.pc);
            }
        }
        self.maple_write(a);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Memory, Video, CCN_INTEVT_ADDRESS, DMAC_CHCR2, DMAC_DMAOR, DMAC_DMATCR2, DMAC_SAR2,
        SB_C2DLEN, SB_C2DSTAT, SB_C2DST,
    };

    /// La griglia delle righe deve coprire tutto il frame: se l'ultima riga
    /// finisce prima della fine del frame, il ciclo che avanza le righe non
    /// termina e il boot si blocca al primo vertical blank.
    #[test]
    fn il_frame_copre_tutte_le_righe() {
        let v = Video::new();
        assert_eq!(v.steps_per_frame, v.steps_per_line * v.lines());
    }

    /// Anche dopo che il gioco scrive i registri SPG la griglia delle righe
    /// deve coprire il frame: il clock video non deve poter ciclare all'infinito.
    #[test]
    fn la_scrivenura_spg_mantiene_la_griglia_alla_lunghezza_del_frame() {
        let mut v = Video::new();
        v.configure(0x0106_0359, 0x0015_0104, 0x0015_0104, 0);
        assert_eq!(v.steps_per_frame, v.steps_per_line * v.lines());
    }

    #[test]
    fn p4_intevt_and_physical_alias_share_one_masked_register() {
        let mut mem = Memory::new();
        mem.write32(CCN_INTEVT_ADDRESS, 0xFFFF_F320);

        assert_eq!(mem.read32(CCN_INTEVT_ADDRESS), 0x320);
        assert_eq!(mem.read32(0x1F00_0028), 0x320);
        assert_eq!(mem.read8(CCN_INTEVT_ADDRESS), 0x20);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn rte_does_not_acknowledge_holly_status() {
        let mut mem = Memory::new();
        mem.iml6nrm = 1 << 3;
        mem.raise_ist(1 << 3);
        mem.irq_active = Some(3);

        mem.on_rte();

        assert_eq!(mem.irq_active, None);
        assert_eq!(mem.istnrm & (1 << 3), 1 << 3);
        assert_eq!(mem.irq_level, 6);

        mem.clear_ist(1 << 3);
        assert_eq!(mem.irq_level, 0);
    }

    #[test]
    fn tmu_counts_down_respects_tstr_prescaler_and_underflow() {
        let mut mem = Memory::new();
        // Stopped channel (TSTR == 0) must not count.
        mem.write32(0xFFD8_000C, 0xFFFF_FFFF);
        mem.tick_video(64);
        assert_eq!(mem.read32(0xFFD8_000C), 0xFFFF_FFFF);

        // Start TMU0 with TCR0=0 (shift 4 = divide by 16).
        mem.write16(0xFFD8_0010, 0);
        mem.write8(0xFFD8_0004, 1);
        let t0 = 0xFFFF_FFFFu32.wrapping_sub(mem.read32(0xFFD8_000C));
        mem.tick_video(64);
        assert_eq!(mem.read32(0xFFD8_000C), 0xFFFF_FFFF - 4);
        let t1 = 0xFFFF_FFFFu32.wrapping_sub(mem.read32(0xFFD8_000C));
        assert!(t1 > t0);

        // Prescaler mode 2 (shift 8 = divide by 256).
        mem.write32(0xFFD8_0018, 100);
        mem.write16(0xFFD8_001C, 2);
        mem.write8(0xFFD8_0004, 0x02);
        mem.tick_video(512);
        assert_eq!(mem.read32(0xFFD8_0018), 98);

        // Underflow reloads from TCOR0 and sets UNF (bit 8) in TCR0.
        mem.write32(0xFFD8_0008, 9);
        mem.write32(0xFFD8_000C, 1);
        mem.write16(0xFFD8_0010, 0);
        mem.write8(0xFFD8_0004, 0x01);
        mem.tick_video(32); // 2 ticks: 1 -> 0 -> 9
        assert_eq!(mem.read32(0xFFD8_000C), 9);
        assert_eq!(mem.read16(0xFFD8_0010) & 0x0100, 0x0100);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn pvr2_yuv420_converter_writes_yuv422_and_raises_irq_bit6() {
        let mut mem = Memory::new();
        // 1x1 macroblock (16x16 texture) at VRAM offset 0x0010_0000.
        mem.write32(0xA05F_814C, 0);
        mem.write32(0xA05F_8148, 0x0010_0000);
        assert_eq!(mem.read32(0xA05F_8150), 0);
        assert_eq!(mem.unmapped_total, 0);

        // Build one 384-byte YUV420 macroblock: U=0x20, V=0xE0, Y=0x80..
        let mut block = [0u8; 384];
        block[0..64].fill(0x20);
        block[64..128].fill(0xE0);
        for i in 0..256 {
            block[128 + i] = i as u8;
        }
        // CH2 DMA route to 0x1080_0000.
        let src = 0xACC2_0000u32;
        let src_off = (src & 0x00FF_FFFF) as usize;
        mem.ram[src_off..src_off + 384].copy_from_slice(&block);
        mem.write32(DMAC_DMAOR, 0x8201);
        mem.write32(DMAC_SAR2, src);
        mem.write32(SB_C2DSTAT, 0x1080_0000);
        mem.write32(SB_C2DLEN, 384);
        mem.write32(SB_C2DST, 1);

        assert_eq!(mem.ta_yuv_dma_count, 1);
        assert_eq!(mem.read32(0xA05F_8150), 1);
        assert_eq!(mem.istnrm & (1 << 6), 1 << 6);
        assert_eq!(mem.istnrm & (1 << 19), 1 << 19);
        // Top-left pair in YUV422: [U, Y00, V, Y01], row 1: [U, Y10, V, Y11].
        assert_eq!(&mem.vram[0x10_0000..0x10_0004], &[0x20, 0x00, 0xE0, 0x01]);
        assert_eq!(&mem.vram[0x10_0020..0x10_0024], &[0x20, 0x08, 0xE0, 0x09]);

        // Also verify Store Queue PREF route (area=4, sub=0x0080_0000).
        mem.clear_ist(1 << 6);
        mem.write32(0xFF00_0038, 0x10);
        for pkt in 0..12 {
            for w in 0..8u32 {
                let off = pkt * 32 + (w as usize) * 4;
                let word = u32::from_le_bytes(block[off..off + 4].try_into().unwrap());
                mem.write32(0xE080_0000 + w * 4, word);
            }
            mem.pref(0xE080_0000);
        }
        assert_eq!(mem.read32(0xA05F_8150), 1);
        assert_eq!(mem.istnrm & (1 << 6), 1 << 6);
        assert_eq!(&mem.vram[0x10_0000..0x10_0004], &[0x20, 0x00, 0xE0, 0x01]);
    }

    #[test]
    fn maple_dma_raises_holly_istnrm_bit12() {
        let mut mem = Memory::new();
        let table = 0x8C00_1000u32;
        let reply = 0x8C00_1100u32;
        // Single last command (op=0, plen=1, get-condition=9 for port A).
        mem.write32(table, 0x8000_0000);
        mem.write32(table + 4, reply);
        mem.write32(table + 8, 0x0000_2009);
        mem.write32(0xA05F_6920, 1 << 12); // IML4NRM
        mem.write32(0xA05F_6C04, table & 0x1FFF_FFE0);
        mem.write32(0xA05F_6C14, 1); // enable
        mem.write32(0xA05F_6C18, 1); // start DMA

        assert_eq!(mem.read32(0xA05F_6900) & (1 << 12), 1 << 12);
        assert_eq!((mem.irq_level, mem.irq_bit), (4, 12));
        // Port A controller reply header advertises VMU subdevice in slot 1 (0x21).
        let hdr = mem.read32(reply);
        assert_eq!(hdr & 0xFF, 0x08);
        assert_eq!((hdr >> 16) & 0xFF, 0x21);
    }

    #[test]
    fn maple_dma_routes_vmu_slot_a1_and_returns_ffffffff_for_empty_ports() {
        let mut mem = Memory::new();
        let table = 0x8C00_2000u32;
        let reply_vmu = 0x8C00_2400u32;
        let reply_empty = 0x8C00_2800u32;

        // Transfer 1: bus 0, reci=0x01 (VMU A1), cmd=0x0A (GetMediaInfo), func=MFID_1_STORAGE.
        mem.write32(table, 0x0000_0002); // op=0, bus=0, plen=3 words, not last
        mem.write32(table + 4, reply_vmu);
        mem.write32(table + 8, 0x0200_010A); // cmd=0x0A, reci=0x01, sender=0x00, words=2
        mem.write32(table + 12, 0x0200_0000); // MFID_1_Storage
        mem.write32(table + 16, 0x0000_0000); // partition 0

        // Transfer 2: bus 1 (Port B, empty), reci=0x60, cmd=0x01 (DeviceRequest), last.
        let t2 = table + 20;
        mem.write32(t2, 0x8001_0000); // last=1, bus=1, op=0, plen=1
        mem.write32(t2 + 4, reply_empty);
        mem.write32(t2 + 8, 0x0040_6001);

        mem.write32(0xA05F_6C04, table & 0x1FFF_FFE0);
        mem.write32(0xA05F_6C14, 1);
        mem.write32(0xA05F_6C18, 1);

        let vmu_hdr = mem.read32(reply_vmu);
        assert_eq!(vmu_hdr & 0xFF, 0x08); // MDRS_DataTransfer
        assert_eq!((vmu_hdr >> 16) & 0xFF, 0x01); // VMU A1 origin
        assert_eq!(mem.read32(reply_vmu + 4), 0x0200_0000); // MFID_1_Storage
        assert_eq!(mem.read32(reply_vmu + 8) & 0xFFFF, 255); // total_size = 255
        assert_eq!(mem.read32(reply_empty), 0xFFFF_FFFF);
    }

    #[test]
    fn aica_irq_tracks_istext_bit1_not_istnrm_bit9() {
        let mut mem = Memory::new();
        mem.write32(0xA05F_6924, 1 << 1); // IML4EXT
        mem.write32(0xA070_28B4, 1 << 10); // MCIEB sample interrupt
        mem.tick_aica_sample();

        assert_ne!(mem.istext & (1 << 1), 0);
        assert_eq!(mem.istnrm & (1 << 9), 0);
        assert_ne!(mem.read32(0xA05F_6900) & 0x4000_0000, 0);
        assert_eq!(mem.irq_level, 4);

        // Acknowledge via MCIRE clears SB_ISTEXT bit 1.
        mem.write32(0xA070_28BC, 1 << 10);
        assert_eq!(mem.istext & (1 << 1), 0);
        assert_eq!(mem.irq_level, 0);
    }

    #[test]
    fn channel2_start_transfers_ram_packets_to_ta_and_completes_dma() {
        let mut mem = Memory::new();
        let source = 0xACC1_7EA0;
        let source_offset = (source & 0x00FF_FFFF) as usize;
        for index in 0..64 {
            mem.ram[source_offset + index] = index as u8;
        }
        mem.regs.insert(DMAC_SAR2, source);
        mem.regs.insert(DMAC_DMAOR, 0x8201);
        mem.regs.insert(DMAC_CHCR2, 0);

        mem.write32(SB_C2DSTAT, 0x1000_0000);
        mem.write32(SB_C2DLEN, 0x40);
        mem.write32(SB_C2DST, 1);

        assert_eq!(mem.ta_dma_count, 1);
        assert_eq!(mem.ta_fifo.len(), 2);
        assert_eq!(mem.ta_fifo[0].0, 0);
        assert_eq!(mem.ta_fifo[0].1, std::array::from_fn(|i| i as u8));
        assert_eq!(mem.ta_fifo[1].1, std::array::from_fn(|i| (i + 32) as u8));
        assert_eq!(mem.register_value(DMAC_SAR2), 0x0CC1_7EE0);
        assert_eq!(mem.register_value(DMAC_DMATCR2), 0);
        assert_eq!(mem.register_value(DMAC_CHCR2) & 0x2, 0x2);
        assert_eq!(mem.register_value(SB_C2DST), 0);
        assert_eq!(mem.register_value(SB_C2DLEN), 0);
        assert_eq!(mem.istnrm & (1 << 19), 1 << 19);
    }

    fn submit_ta_fixture(mem: &mut Memory, packets: &[[u32; 8]]) {
        let source = 0xACC1_7EA0;
        let mut offset = (source & 0x00FF_FFFF) as usize;
        for packet in packets {
            for word in packet {
                mem.ram[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
                offset += 4;
            }
        }
        mem.write32(DMAC_SAR2, source);
        mem.write32(DMAC_DMAOR, 0x8201);
        mem.write32(SB_C2DSTAT, 0x1000_0000);
        mem.write32(SB_C2DLEN, (32 * packets.len()) as u32);
        mem.write32(SB_C2DST, 1);
    }

    #[test]
    fn pal_ta_fixtures_signal_list_end_separately_from_channel2_completion() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        // Exact register-observed parameter headers, followed by a zero EOL packet.
        for (pcw, eol_bit) in [(0x8000_0000, 7), (0x8100_0000, 8), (0x8200_0000, 9)] {
            mem.write32(0xA05F_8144, 0x8000_0000);
            let eol = 1 << eol_bit;
            mem.write32(0xA05F_6930, eol);
            submit_ta_fixture(&mut mem, &[
                [pcw, 0, 0x0080_0400, 0, u32::MAX, u32::MAX, u32::MAX, u32::MAX],
                [0; 8],
            ]);
            assert_eq!(mem.read32(istnrm), ch2 | eol);
            assert_eq!((mem.irq_level, mem.irq_bit), (6, eol_bit));
            mem.write32(istnrm, eol);
            assert_eq!(mem.read32(istnrm), ch2);
            assert_eq!(mem.irq_level, 0);
            mem.write32(istnrm, ch2);
        }
    }

    #[test]
    fn ta_end_uses_active_header_across_dma_boundaries() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[[0x8200_0000; 8]]);
        assert_eq!(mem.read32(istnrm), ch2);
        mem.write32(istnrm, ch2);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm), ch2 | (1 << 9));
    }

    #[test]
    fn ta_modifier_vertex_tail_cannot_be_mistaken_for_end_of_list() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[
            [0x8100_0000; 8],
            [0xE000_0000; 8],
            [0; 8],
        ]);
        assert_eq!(mem.read32(istnrm), ch2);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm), ch2 | (1 << 8));
    }

    #[test]
    fn ta_unmodeled_vertex_format_does_not_invent_list_end() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[[0x8000_005C; 8], [0; 8]]);
        assert_eq!(mem.read32(istnrm), ch2);
        mem.write32(0xA05F_8160, 0);
        submit_ta_fixture(&mut mem, &[[0x8000_0000; 8], [0; 8]]);
        assert_eq!(mem.read32(istnrm), ch2 | (1 << 7));
    }

    #[test]
    fn only_the_actual_start_render_register_is_classified_as_render_start() {
        let mut mem = Memory::new();
        mem.write32(0xA05F_8044, 0x0080_0004);
        assert_eq!(mem.startrender_write, None);
        assert!(!mem.render_done_pending);

        mem.write32(0xA05F_8014, 0xFFFF_FFFF);
        assert_eq!(mem.startrender_write, Some(0xFFFF_FFFF));
        assert!(mem.render_done_pending);

        mem.tick_video(1);
        assert!(!mem.render_done_pending);
        assert_eq!(mem.istnrm & 0x7, 0x7);
    }

    #[test]
    fn pal_hblank_mode_zero_only_interrupts_at_the_selected_line() {
        let mut mem = Memory::new();
        // Value written by the verified PAL boot, comparator line 0.
        mem.write32(0xA05F_80C8, 0x0345_0000);
        mem.tick_video(0);
        let line = mem.video.steps_per_line;
        mem.tick_video(line);
        assert_eq!(mem.istnrm & (1 << 5), 0);
        mem.video.position = mem.video.steps_per_frame - 1;
        mem.tick_video(1);
        assert_eq!(mem.istnrm & (1 << 5), 1 << 5);
    }

    #[test]
    fn hblank_mode_two_and_vblank_can_interrupt_on_the_same_line() {
        let mut mem = Memory::new();
        mem.write32(0xA05F_80C8, 2 << 12);
        // Vertical blank-in on scanline 1.
        mem.write32(0xA05F_80CC, 0x0015_0001);
        mem.tick_video(0);
        let line = mem.video.steps_per_line;
        mem.tick_video(line);
        assert_eq!(mem.istnrm & 0x28, 0x28);
    }

    #[test]
    fn polling_spg_status_advances_the_video_clock_by_one_line() {
        let mut mem = Memory::new();
        for _ in 0..100 {
            mem.tick_video(1);
        }
        let prima = mem.read32(0xA05F_810C) & 0x3ff;
        let dopo = mem.read32(0xA05F_810C) & 0x3ff;
        // Due letture ravvicinate: il clock video avanza di una riga sola.
        assert_eq!(dopo, (prima + 1) % 262);
    }

    #[test]
    fn g2_dma_copies_ram_to_aica_and_raises_per_channel_irq() {
        let mut mem = Memory::new();
        let src = 0x0C00_1000u32;
        let dst = 0x0080_2000u32;
        let payload = [0x11u8, 0x22, 0x33, 0x44, 0xAA, 0xBB, 0xCC, 0xDD];
        mem.ram[0x1000..0x1000 + payload.len()].copy_from_slice(&payload);

        // Channel 0 (AICA): STAG=dst, STAR=src, LEN=8, DIR=0, EN=1, ST=1
        mem.write32(0xA05F_7800, dst);
        mem.write32(0xA05F_7804, src);
        mem.write32(0xA05F_7808, payload.len() as u32);
        mem.write32(0xA05F_780C, 0);
        mem.write32(0xA05F_7814, 1);
        mem.write32(0xA05F_7818, 1);

        assert_eq!(&mem.aica[0x2000..0x2000 + payload.len()], &payload);
        assert_eq!(mem.g2.channels[0].st, 0);
        assert_eq!(mem.g2.channels[0].len, 0);
        assert_eq!(mem.g2.channels[0].susp & crate::dc::g2::SUSP_DONE, crate::dc::g2::SUSP_DONE);
        assert_eq!(mem.istnrm & (1 << 15), 1 << 15);
        assert_eq!(mem.istnrm & (1 << 16), 0);

        // Channel 1 (Ext1): raises bit 16
        mem.write32(0xA05F_7820, 0x0500_0100);
        mem.write32(0xA05F_7824, src);
        mem.write32(0xA05F_7828, payload.len() as u32);
        mem.write32(0xA05F_782C, 0);
        mem.write32(0xA05F_7834, 1);
        mem.write32(0xA05F_7838, 1);

        let got: Vec<u8> = (0..payload.len() as u32)
            .map(|i| mem.read8(0x0500_0100 + i))
            .collect();
        assert_eq!(got, payload);
        assert_eq!(mem.istnrm & (1 << 16), 1 << 16);
    }

    #[test]
    fn address_below_g2_base_does_not_underflow() {
        let mut mem = Memory::new();
        assert_eq!(mem.read8(0x0000_0000), 0);
        mem.write8(0x0000_0000, 0);
    }

    #[test]
    fn channel2_texture_dma_copies_ram_to_vram_and_raises_ch2_irq() {
        let mut mem = Memory::new();
        let src = 0xAC00_2000u32;
        let src_off = (src & 0x00FF_FFFF) as usize;
        for i in 0..64 {
            mem.ram[src_off + i] = (i as u8).wrapping_mul(3);
        }
        mem.write32(DMAC_DMAOR, 0x0000_8201);
        mem.write32(DMAC_SAR2, src);
        mem.write32(SB_C2DSTAT, 0x1152_C000);
        mem.write32(SB_C2DLEN, 64);
        mem.write32(SB_C2DST, 1);

        assert_eq!(mem.ta_tex_dma_count, 1);
        assert_eq!(mem.ta_tex_bytes, 64);
        assert_eq!(mem.register_value(SB_C2DST), 0);
        assert_eq!(mem.register_value(SB_C2DLEN), 0);
        assert_eq!(mem.istnrm & (1 << 19), 1 << 19);
        assert_eq!(&mem.vram[0x52_C000..0x52_C040], &mem.ram[src_off..src_off + 64]);
    }

    #[test]
    fn aica_rtc_reads_and_respects_write_enable() {
        let mut mem = Memory::new();
        assert_eq!(mem.read32(0xA071_0000), 0x5E5B);
        assert_eq!(mem.read32(0xA071_0004), 0x0000);
        // Write ignored while write-enable is 0.
        mem.write32(0xA071_0000, 0x1234);
        mem.write32(0xA071_0004, 0x5678);
        assert_eq!(mem.rtc_secs, 0x5E5B_0000);
        // Enable writes and update both halves.
        mem.write32(0xA071_0008, 1);
        mem.write32(0xA071_0000, 0x1234);
        mem.write32(0xA071_0004, 0x5678);
        assert_eq!(mem.read32(0xA071_0000), 0x1234);
        assert_eq!(mem.read32(0xA071_0004), 0x5678);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn oc_address_array_access_is_noop_without_unmapped_noise() {
        let mut mem = Memory::new();
        mem.write32(0xF400_0000, 0xDEAD_BEEF);
        mem.write32(0xF400_3FFC, 0xCAFE_BABE);
        assert_eq!(mem.read32(0xF400_0000), 0);
        assert_eq!(mem.read32(0xF400_3FFC), 0);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn maple_reply_encodes_buttons_active_low() {
        let mut mem = Memory::new();
        let (code, payload) = mem.maple_reply(9, 0x20);
        assert_eq!(code, 0x08);
        assert_eq!(u16::from_le_bytes([payload[4], payload[5]]), 0xFFFF);

        mem.pad.buttons = 0x08; // START
        let (_, payload_start) = mem.maple_reply(9, 0x20);
        assert_eq!(u16::from_le_bytes([payload_start[4], payload_start[5]]), 0xFFF7);

        // Verify all mapped Dreamcast controller bits (flycast gamepad.h) encode active-low.
        for bit in [0x0002u16, 0x0004, 0x0008, 0x0010, 0x0020, 0x0040, 0x0080, 0x0200, 0x0400] {
            mem.pad.buttons = bit;
            let (_, payload_btn) = mem.maple_reply(9, 0x20);
            assert_eq!(u16::from_le_bytes([payload_btn[4], payload_btn[5]]), (!bit) | 0xF901);
        }
    }

    #[test]
    fn vram_64bit_window_writes_into_vram_without_unmapped_noise() {
        let mut mem = Memory::new();
        mem.write32(0xA459_F000, 0x1234_5678);
        assert_eq!(
            u32::from_le_bytes([
                mem.vram[0x59_F000],
                mem.vram[0x59_F001],
                mem.vram[0x59_F002],
                mem.vram[0x59_F003],
            ]),
            0x1234_5678
        );
        assert_eq!(mem.read32(0xA459_F000), 0x1234_5678);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn vram32_offset_separates_64bit_and_32bit_views_and_preserves_words() {
        use super::vram32_offset;
        let mut mem = Memory::new();
        // Texture at 64-bit 0xA460_0000 must not collide with framebuffer at 32-bit 0xA560_0000.
        mem.write32(0xA460_0000, 0xAAAA_BBBB);
        mem.write32(0xA560_0000, 0x1122_3344);
        assert_eq!(mem.read32(0xA460_0000), 0xAAAA_BBBB);
        assert_eq!(mem.read32(0xA560_0000), 0x1122_3344);
        assert_eq!(vram32_offset(0x0020_0000), 0x0040_0000);
        assert_eq!(vram32_offset(0x0060_0000), 0x0040_0004);
        assert_eq!(vram32_offset(0x0020_0004), 0x0040_0008);
        assert_eq!(vram32_offset(0x0020_0001), 0x0040_0001);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn area0_does_not_hijack_store_queue_addresses_into_aica() {
        let mut mem = Memory::new();
        mem.write32(0xE0F7_B2C0, 0xCAFE_BABE);
        assert_eq!(mem.read32(0xE0F7_B2C0), 0xCAFE_BABE);
        assert!(mem.aica.iter().all(|&b| b == 0));
    }

    #[test]
    fn store_queue_pref_flushes_to_ram_ta_and_vram64() {
        let mut mem = Memory::new();
        // QACR0 = area 3 (RAM: 0x0C)
        mem.write32(0xFF00_0038, 0x0C);
        for i in 0..8u32 {
            mem.write32(0xE000_2000 + i * 4, 0x100 + i);
        }
        mem.pref(0xE000_2000);
        assert_eq!(mem.sq_flush_count, 1);
        assert_eq!(mem.read32(0x8C00_2000), 0x100);
        assert_eq!(mem.read32(0x8C00_201C), 0x107);

        // QACR1 = area 4 (TA FIFO: 0x10)
        let unmapped_before = mem.unmapped_total;
        mem.write32(0xA05F_8144, 0x8000_0000);
        let unmapped_after_init = mem.unmapped_total;
        mem.write32(0xFF00_003C, 0x10);
        mem.write32(0xE000_0020, 0x8000_0000); // opaque polygon header
        for i in 1..8u32 {
            mem.write32(0xE000_0020 + i * 4, 0);
        }
        mem.pref(0xE000_0020);
        assert_eq!(mem.ta_fifo.len(), 1);

        // QACR0 = area 4 (64-bit VRAM: 0x1100_0000)
        mem.write32(0xFF00_0038, 0x10);
        mem.write32(0xE100_1000, 0xDEAD_BEEF);
        mem.pref(0xE100_1000);
        assert_eq!(mem.read32(0xA400_1000), 0xDEAD_BEEF);
        assert_eq!(unmapped_before, 0);
        assert_eq!(mem.unmapped_total, unmapped_after_init);
    }

    #[test]
    fn area3_ram_mirrors_alias_16mb_main_ram() {
        let mut mem = Memory::new();
        mem.write32(0x8C5B_0000, 0x1357_9BDF);
        for alias in [0x8D5B_0000u32, 0x8E5B_0000, 0x8F5B_0000, 0xAE5B_0000, 0x0E5B_0000] {
            assert_eq!(mem.read32(alias), 0x1357_9BDF, "alias {alias:#x}");
        }
        mem.write32(0x8E5B_0004, 0x2468_ACE0);
        assert_eq!(mem.read32(0x8C5B_0004), 0x2468_ACE0);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn ta_framing_handles_textured_headers_sprites_and_double_buffer() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        // Frame 0 into ISP_BASE = 0x0000_0000
        mem.write32(0xA05F_8128, 0x0000_0000);
        mem.write32(0xA05F_8144, 0x8000_0000);
        // Textured sprite (para 5, bit 3) + 64-byte vertex + EOL
        submit_ta_fixture(&mut mem, &[
            [0xA000_0008, 0, 0, 0, 0, 0, 0, 0],
            [0xF000_0000, 0, 0, 0, 0, 0, 0, 0],
            [0; 8], // 2nd half of 64B sprite vertex (must not fire EOL)
        ]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 0);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
        mem.write32(istnrm, ch2 | (1 << 7));

        // Frame 1 into ISP_BASE = 0x0040_0000 must not erase frame 0 stream.
        mem.write32(0xA05F_8128, 0x0040_0000);
        mem.write32(0xA05F_8144, 0x8000_0000);
        assert_eq!(mem.ta_streams.get(&0x0000_0000).map(Vec::len), Some(4));
        assert_eq!(mem.ta_streams.get(&0x0040_0000).map(Vec::len), Some(0));

        // 64-byte textured intensity+offset polygon header (col=2, tex=1, off=1 -> 0x2C) followed by 0 EOL
        submit_ta_fixture(&mut mem, &[
            [0x8000_002C, 0, 0, 0, 0, 0, 0, 0],
            [0; 8], // 2nd half of 64B header (must not fire EOL)
        ]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 0);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
    }

    #[test]
    fn ta_framing_matches_flycast_32b_header_for_untextured_offset_and_twovol_intensity2() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;

        // Flycast ta.cpp:396-410: vol=0, col=2, tex=0, off=1 (0x8000_0024) is 32B Polygon Type 1.
        mem.write32(0xA05F_8128, 0x0000_0000);
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[
            [0x8000_0024, 0, 0, 0, 0x3F80_0000, 0x3F80_0000, 0x3F80_0000, 0x3F80_0000],
            [0xF000_0000, 0, 0, 0, 0, 0, 0x3F80_0000, 0],
        ]);
        // After 32B header + 32B vertex, TA must still be Active (not skip_next), so EOL fires immediately.
        assert_eq!(mem.read32(istnrm) & (1 << 7), 0);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
        mem.write32(istnrm, ch2 | (1 << 7));

        // Flycast ta.cpp:427-430: vol=1, col=3, tex=1 (0x8000_0078) is 32B Polygon Type 3 + 64B vertices.
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[
            [0x8000_0078, 0, 0, 0, 0, 0, 0, 0],
            [0xF000_0000, 0, 0, 0, 0, 0, 0, 0],
            [0xC122_3C53, 0, 0, 0, 0, 0, 0, 0], // 2nd half of 64B vertex (float -10.14, para=6 if misframed)
            [0; 8], // EOL
        ]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
    }

    #[test]
    fn ram_block_and_g2_copy_preserve_ram_vram_and_aica_regions() {
        let mut mem = Memory::new();
        let data: Vec<u8> = (0..64).map(|i| i as u8).collect();
        mem.write_ram_block(0x8C02_0000, &data);
        assert_eq!(&mem.ram[0x20000..0x20040], &data[..]);

        mem.g2_copy(0x8C02_0000, 0x8C03_0000, 64);
        assert_eq!(&mem.ram[0x30000..0x30040], &data[..]);

        mem.g2_copy(0x8C02_0000, 0xA400_0000, 64);
        assert_eq!(&mem.vram[..64], &data[..]);
        mem.g2_copy(0xA400_0000, 0xA401_0000, 64);
        assert_eq!(&mem.vram[0x10000..0x10040], &data[..]);

        mem.g2_copy(0x8C02_0000, 0xA080_0100, 64);
        assert_eq!(&mem.aica[0x100..0x140], &data[..]);
        mem.g2_copy(0xA080_0100, 0xA080_0200, 64);
        assert_eq!(&mem.aica[0x200..0x240], &data[..]);
    }

    #[test]
    fn ta_empty_eol_with_sq_residue_raises_list_end_irq() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        mem.write32(0xA05F_8144, 0x8000_0000);
        // Observed in Sega GT at step 6,698,452,848: empty list 0 EOL with stale SQ words in [1..6].
        submit_ta_fixture(&mut mem, &[[
            0x0000_0000, 0xC880_0000, 0x2089_A4ED, 0x3F61_9B15,
            0x3F80_0002, 0x3F80_0002, 0x0000_0000, 0x0000_0000,
        ]]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
    }
}
