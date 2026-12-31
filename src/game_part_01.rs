use crate::dc;
use crate::disc::Disc;

/// Watchdog sample: LAST_PC/LAST_STAGE track coarse execution progress; the
/// interpreter updates them every 4096 instructions, without per-instruction
/// stage transitions for performance.
pub static LAST_PC: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static LAST_STAGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[derive(Clone, Debug)]
pub struct BootEvent {
    pub instruction: u64,
    pub kind: &'static str,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct MissingAotEntry {
    pub pc: u32,
    pub caller_pc: u32,
    pub caller_op: crate::sh4::Op,
    pub first_step: u64,
    pub hits: u64,
    pub in_image: bool,
}

#[derive(Clone, Debug)]
pub struct UnemittedOpHit {
    pub op: crate::sh4::Op,
    pub first_pc: u32,
    pub first_raw: u16,
    pub first_step: u64,
    pub hits: u64,
}

pub struct AotAudit {
    pub image: Vec<u8>,
    pub known_blocks: std::collections::HashSet<u32>,
    pub context_pcs: std::collections::HashSet<u32>,
    pub missing_entries: std::collections::BTreeMap<u32, MissingAotEntry>,
    pub unemitted_ops: std::collections::BTreeMap<String, UnemittedOpHit>,
    pub need_block_lookup: bool,
    pub last_ctrl_pc: u32,
    pub last_ctrl_op: crate::sh4::Op,
    op_supported_normal: [u8; 256],
    op_supported_ctx: [u8; 256],
}

impl AotAudit {
    pub fn new(
        image: Vec<u8>,
        known_blocks: std::collections::HashSet<u32>,
        context_pcs: std::collections::HashSet<u32>,
    ) -> Self {
        Self {
            image,
            known_blocks,
            context_pcs,
            missing_entries: std::collections::BTreeMap::new(),
            unemitted_ops: std::collections::BTreeMap::new(),
            need_block_lookup: true,
            last_ctrl_pc: 0,
            last_ctrl_op: crate::sh4::Op::Nop,
            op_supported_normal: [0; 256],
            op_supported_ctx: [0; 256],
        }
    }

    pub fn has_block(&self, pc: u32) -> bool {
        if self.known_blocks.contains(&pc) {
            return true;
        }
        (0xAC00_0000..=0xACFF_FFFF).contains(&pc)
            && self.known_blocks.contains(&pc.wrapping_sub(0x2000_0000))
    }

    fn is_control_op(op: crate::sh4::Op) -> bool {
        matches!(
            op,
            crate::sh4::Op::Bra
                | crate::sh4::Op::Bsr
                | crate::sh4::Op::Bt
                | crate::sh4::Op::Bf
                | crate::sh4::Op::BtS
                | crate::sh4::Op::BfS
                | crate::sh4::Op::Jmp
                | crate::sh4::Op::Jsr
                | crate::sh4::Op::Braf
                | crate::sh4::Op::Bsrf
                | crate::sh4::Op::Rts
                | crate::sh4::Op::Rte
        )
    }

    #[inline]
    fn check_op(&mut self, pc: u32, raw: u16, op: crate::sh4::Op, step: u64) {
        let idx = op as usize;
        let ctx = !self.context_pcs.is_empty() && self.context_pcs.contains(&pc);
        let cache = if ctx {
            &mut self.op_supported_ctx
        } else {
            &mut self.op_supported_normal
        };
        let state = cache[idx];
        let supported = if state != 0 {
            state == 1
        } else {
            let ok = crate::sh4::emit::supports_op(op, ctx);
            cache[idx] = if ok { 1 } else { 2 };
            ok
        };
        if !supported {
            let key = format!("{op:?}");
            let entry = self.unemitted_ops.entry(key).or_insert(UnemittedOpHit {
                op,
                first_pc: pc,
                first_raw: raw,
                first_step: step,
                hits: 0,
            });
            entry.hits += 1;
        }
    }

    fn observe_step(&mut self, pc: u32, step: u64, mem: &mut dc::mem::Memory) {
        if self.need_block_lookup {
            if !self.has_block(pc) {
                let base = if (0xAC00_0000..=0xACFF_FFFF).contains(&pc) {
                    0xAC01_0000u32
                } else {
                    0x8C01_0000u32
                };
                let in_image = pc >= base
                    && (pc.wrapping_sub(base) as usize) + 2 <= self.image.len()
                    && (pc & 1) == 0;
                let entry = self.missing_entries.entry(pc).or_insert(MissingAotEntry {
                    pc,
                    caller_pc: self.last_ctrl_pc,
                    caller_op: self.last_ctrl_op,
                    first_step: step,
                    hits: 0,
                    in_image,
                });
                entry.hits += 1;
                if in_image {
                    let discovered =
                        crate::sh4::discover::discover_from(&self.image, base, &[pc], 64);
                    for func in &discovered {
                        for block in &func.blocks {
                            self.known_blocks.insert(block.addr);
                        }
                    }
                } else {
                    self.known_blocks.insert(pc);
                }
            }
            self.need_block_lookup = false;
        }
        let word = mem.read16(pc);
        let insn = crate::sh4::decode(word, pc);
        self.check_op(pc, word, insn.op, step);
        if insn.op.is_delayed() {
            let dpc = pc.wrapping_add(2);
            let dword = mem.read16(dpc);
            let dinsn = crate::sh4::decode(dword, dpc);
            self.check_op(dpc, dword, dinsn.op, step);
        }
        if Self::is_control_op(insn.op) {
            self.need_block_lookup = true;
            self.last_ctrl_pc = pc;
            self.last_ctrl_op = insn.op;
        }
    }
}

fn untranslated_native_reason(native: bool, pc: u32) -> Option<String> {
    native.then(|| format!("AOT block not compiled for guest PC 0x{pc:08x}"))
}

fn check_guest_image_fits(ram_len: usize, base: usize, data_len: usize) -> Result<(), String> {
    if data_len > ram_len.saturating_sub(base) {
        Err(format!("1ST_READ.BIN too large for guest RAM: {data_len} bytes"))
    } else {
        Ok(())
    }
}

/// Fixed-size 64-entry ring buffer of recent guest PCs (zero heap churn).
#[derive(Clone)]
pub struct PcRing {
    buf: [u32; 64],
    head: usize,
    len: usize,
}

impl Default for PcRing {
    fn default() -> Self {
        Self { buf: [0; 64], head: 0, len: 0 }
    }
}

impl PcRing {
    #[inline(always)]
    pub fn push(&mut self, pc: u32) {
        self.buf[self.head] = pc;
        self.head = (self.head + 1) & 63;
        if self.len < 64 {
            self.len += 1;
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        let start = if self.len < 64 { 0 } else { self.head };
        (0..self.len).map(move |i| self.buf[(start + i) & 63])
    }
}

pub struct Game {
    pub cpu: dc::Cpu,
    /// L'ARM7 dell'AICA: esegue il programma del suono che il gioco copia
    /// nella wave memory.
    pub arm7: dc::arm7::Arm7,
    pub bios: dc::bios::Bios,
    pub disc: Disc,
    pub entry: u32,
    pub program_sha256: String,
    /// Motivo per cui l'esecuzione si è fermata, se si è fermata.
    pub stopped: Option<String>,
    /// Indirizzo da sorvegliare: chi lo scrive e con che valore.
    pub watch: Option<u32>,
    /// (PC osservato, valore osservato, PR osservato). In AOT il PC è quello
    /// d'ingresso al blocco e PR è letto dopo, quindi possono non coincidere
    /// con il singolo store.
    pub watch_hits: Vec<(u32, u32, u32)>,
    /// Blocchi di codice tradotto eseguiti in nativo.
    pub native_blocks: u64,
    /// Ordered host-visible boot events (BIOS calls and delivered IRQs only).
    pub events: Vec<BootEvent>,
    /// Ultimi indirizzi eseguiti, per capire dove si è rotto il flusso.
    pub recent: PcRing,
    /// Prima volta che PR è diventato un indirizzo fuori dalla RAM:
    /// (istruzione che lo ha causato, PR, R15).
    pub bad_pr: Option<(u32, u32, u32)>,
    /// Prima volta che la pila è scesa sotto l'area di guardia: (istruzione, R15).
    pub sp_low: Option<(u32, u32)>,
    /// Frame mostrato dal PVR2, se il guest ha abilitato il display.
    pub frame: Option<dc::pvr2::Frame>,
    /// Campioni di PC per capire dove passa il tempo (diagnostica).
    pub hotspots: std::collections::BTreeMap<u32, u32>,
    pub hotspot: bool,
    /// Punto di rottura per la diagnostica: si ferma lì e stampa lo stato.
    pub break_at: Option<u32>,
    /// Fast-forward the verified side-effect-free SH-4 spin loop scanline-by-scanline.
    pub idle_skip: bool,
    /// Number of SH-4 cycles fast-forwarded in idle wait loops (diagnostic).
    pub idle_skipped_steps: u64,
    /// Optional single-pass AOT coverage & opcode gap audit (interpreter mode only).
    pub aot_audit: Option<AotAudit>,
}

