//! Interfaccia ATA del GD-ROM (bus G1, 0x005F7000-0x005F70FF).
//!
//! Il drive e' ATAPI-like: il guest scrive il comando nel registro Status,
//! poi manda un pacchetto di 12 byte nel registro Data, poi legge stato e
//! dati. Mappa dei registri (riferimento hardware Dreamcast, sezione
//! "GD-ROM registers (G1 bus, ATAPI-like)"):
//!
//! | 0x005F7018 | Alt Status            |
//! | 0x005F7080 | Data (16 bit PIO)     |
//! | 0x005F7084 | Error / Features      |
//! | 0x005F7088 | IntReason / SectorCount |
//! | 0x005F708C | SectorNumber          |
//! | 0x005F7090 | ByteCountLow          |
//! | 0x005F7094 | ByteCountHigh         |
//! | 0x005F7098 | DriveSelect           |
//! | 0x005F709C | Status / Command      |
//!
//! Comandi ATAPI: 0xA0 PACKET (12 byte), 0x08 soft reset, 0x90 diagnostica,
//! 0xA1 identify.

pub const ALT_STATUS: u32 = 0x005F_7018;
pub const DATA: u32 = 0x005F_7080;
pub const ERROR: u32 = 0x005F_7084;
pub const INT_REASON: u32 = 0x005F_7088;
pub const SECTOR_NUMBER: u32 = 0x005F_708C;
pub const BYTE_COUNT_LOW: u32 = 0x005F_7090;
pub const BYTE_COUNT_HIGH: u32 = 0x005F_7094;
pub const DRIVE_SELECT: u32 = 0x005F_7098;
pub const STATUS: u32 = 0x005F_709C;

/// Il pacchetto ATAPI fa 12 byte.
pub const PACKET_LEN: usize = 12;

/// Bit di stato ATAPI (registro 0x005F709C).
pub const ERR: u32 = 1 << 3;
pub const DRQ: u32 = 1 << 4;
pub const DRDY: u32 = 1 << 6;
pub const BSY: u32 = 1 << 7;

/// Interrupt Reason (0x005F7088): bit 0 = IO (0 = toward the drive),
/// bit 1 = CoD (1 = command), bit 2 = DRQ.
pub const REASON_COMMAND: u32 = 0b110;

/// Comando PACKET: il guest manda subito i 12 byte del pacchetto.
pub const CMD_PACKET: u8 = 0xA0;

/// Errore ABRT: comando non supportato.
const ABRT: u32 = 0x04;

pub struct Ata {
    status: u32,
    error: u32,
    features: u32,
    int_reason: u32,
    sector_count: u32,
    sector_number: u32,
    byte_count: u32,
    drive_select: u32,
    /// Pacchetto in arrivo: 12 byte.
    packet: Vec<u8>,
    /// Dati in uscita, letti a 16 bit alla volta.
    out: Vec<u16>,
    out_pos: usize,
    /// Registro delle operazioni, per il report del boot.
    pub log: Vec<String>,
    /// Accessi ai registri, per capire cosa chiede il guest.
    pub access_log: Vec<String>,
}

impl Ata {
    pub fn new() -> Ata {
        Ata {
            status: DRDY,
            error: 0,
            features: 0,
            int_reason: 0,
            sector_count: 0,
            sector_number: 0,
            byte_count: 0,
            drive_select: 0,
            packet: Vec::new(),
            out: Vec::new(),
            out_pos: 0,
            log: Vec::new(),
            access_log: Vec::new(),
        }
    }

    /// Registra un accesso ai registri del drive.
    fn note_access(&mut self, phys: u32, write: bool, value: u32) {
        if self.access_log.len() < 60 {
            self.access_log.push(format!(
                "{} 0x{phys:08x} = 0x{value:04x}",
                if write { "W" } else { "R" }
            ));
        }
    }

    fn note(&mut self, what: String) {
        if self.log.len() < 40 {
            self.log.push(what);
        }
    }

    /// Indirizzi gestiti da questa interfaccia: i registri del drive
    /// (0x005F7000-0x005F70FF) e quelli del DMA GD-ROM (0x005F7400-0x005F74FF),
    /// come nel driver gdrom del kernel Linux.
    pub fn owns(phys: u32) -> bool {
        (0x005F_7000..=0x005F_70FF).contains(&phys)
            || (0x005F_7400..=0x005F_74FF).contains(&phys)
    }

    pub fn read16(&mut self, phys: u32) -> u16 {
        let v = self.read_reg(phys);
        self.note_access(phys, false, v as u32);
        v
    }

    /// Lettura di un registro del drive.
    fn read_reg(&mut self, phys: u32) -> u16 {
        match phys {
            DATA => {
                let v = self.out.get(self.out_pos).copied().unwrap_or(0);
                self.out_pos += 1;
                if self.out_pos >= self.out.len() {
                    self.out_pos = 0;
                    self.out.clear();
                    self.status &= !DRQ;
                }
                v
            }
            ERROR => (self.error & 0xFF) as u16,
            INT_REASON => (self.int_reason & 0xFF) as u16,
            SECTOR_NUMBER => (self.sector_number & 0xFF) as u16,
            BYTE_COUNT_LOW => (self.byte_count & 0xFF) as u16,
            BYTE_COUNT_HIGH => ((self.byte_count >> 8) & 0xFF) as u16,
            DRIVE_SELECT => (self.drive_select & 0x0F) as u16,
            STATUS | ALT_STATUS => (self.status & 0xFF) as u16,
            _ => 0,
        }
    }

    /// Lettura a 8 bit: i registri del drive, tranne i dati, si leggono a
    /// un byte (Sega, "Dev.Box System Architecture" 8.4.4). Il registro dati
    /// restituisce la parola corrente senza consumarla: una lettura a byte
    /// non deve mangiare mezza parola.
    pub fn read8(&mut self, phys: u32) -> u8 {
        let v = match phys {
            DATA => self.out.get(self.out_pos).copied().unwrap_or(0) as u8,
            _ => self.read_reg(phys) as u8,
        };
        self.note_access(phys, false, v as u32);
        v
    }

    pub fn read32(&mut self, phys: u32) -> u32 {
        let lo = self.read16(phys) as u32;
        let hi = self.read16(phys + 2) as u32;
        lo | (hi << 16)
    }

    pub fn write16(&mut self, phys: u32, v: u16) {
        self.note_access(phys, true, v as u32);
        match phys {
            DATA => {
                self.push_packet_byte(v as u8);
                self.push_packet_byte((v >> 8) as u8);
            }
            _ => self.write_reg(phys, v),
        }
    }

    /// Scrittura a 8 bit: il registro dati accetta un byte alla volta, gli
    /// altri registri si scrivono a un byte.
    pub fn write8(&mut self, phys: u32, v: u8) {
        self.note_access(phys, true, v as u32);
        match phys {
            DATA => self.push_packet_byte(v),
            _ => self.write_reg(phys, v as u16),
        }
    }

    /// Accumula i byte del pacchetto: quando sono 12 il pacchetto e' pronto.
    fn push_packet_byte(&mut self, b: u8) {
        self.packet.push(b);
        if self.packet.len() >= PACKET_LEN {
            let packet = std::mem::take(&mut self.packet);
            self.execute(&packet);
        }
    }

    fn write_reg(&mut self, phys: u32, v: u16) {
        match phys {
            ERROR => self.features = v as u32,
            INT_REASON => self.sector_count = v as u32,
            SECTOR_NUMBER => self.sector_number = v as u32,
            BYTE_COUNT_LOW => {
                self.byte_count = (self.byte_count & 0xFF00) | v as u32;
            }
            BYTE_COUNT_HIGH => {
                self.byte_count = (self.byte_count & 0x00FF) | ((v as u32) << 8);
            }
            DRIVE_SELECT => self.drive_select = v as u32,
            STATUS => self.command(v as u8),
            _ => {}
        }
    }

    pub fn write32(&mut self, phys: u32, v: u32) {
        self.write16(phys, v as u16);
        self.write16(phys + 2, (v >> 16) as u16);
    }

    /// Esegue un comando ATAPI scritto nel registro Status.
    fn command(&mut self, cmd: u8) {
        match cmd {
            CMD_PACKET => {
                self.packet.clear();
                // Il drive segnala "pronto a ricevere il pacchetto comando".
                self.status = DRDY | DRQ;
                self.int_reason = REASON_COMMAND;
                self.note(format!("ATA PACKET: attende {PACKET_LEN} byte"));
            }
            0x08 => {
                self.status = DRDY;
                self.error = 0;
                self.note("ATA soft reset".to_owned());
            }
            other => {
                self.note(format!("ATA comando 0x{other:02x} non implementato"));
                self.error = ABRT;
                self.status = ERR | DRDY;
            }
        }
    }

    /// Esegue il pacchetto ricevuto: per ora lo registra, i comandi del
    /// GD-ROM si implementano quando il guest li usa davvero.
    fn execute(&mut self, packet: &[u8]) {
        let hex: String = packet
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ");
        self.note(format!("ATA pacchetto: {hex}"));
        self.error = ABRT;
        self.status = ERR | DRDY;
        self.int_reason = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Il pacchetto ATAPI sono 12 byte: scritti a byte o a 6 word devono
    /// arrivare al drive identici.
    #[test]
    fn pacchetto_scritto_a_byte_equivale_a_sei_word() {
        let byte: [u8; 12] = [0x30, 0x20, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0x01];
        let mut a = Ata::new();
        a.write8(STATUS, CMD_PACKET);
        for b in byte {
            a.write8(DATA, b);
        }
        let mut b = Ata::new();
        b.write16(STATUS, CMD_PACKET as u16);
        for w in byte.chunks(2) {
            b.write16(DATA, u16::from_le_bytes([w[0], w[1]]));
        }
        let atteso = format!(
            "ATA pacchetto: {}",
            byte.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
        );
        assert!(a.log.contains(&atteso));
        assert!(b.log.contains(&atteso));
    }

    /// Una lettura a byte del registro dati non deve consumare la parola.
    #[test]
    fn lettura_a_byte_del_registro_dati_non_consuma_la_parola() {
        let mut ata = Ata::new();
        ata.out = vec![0x1234];
        assert_eq!(ata.read8(DATA), 0x34);
        assert_eq!(ata.out_pos, 0);
    }
}
