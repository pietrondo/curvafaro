//! Verifica della copia del gioco e confronto delle tracce di esecuzione.
//!
//! Modello (come nel riferimento Voldorium): la copia dell'utente viene
//! identificata con SHA-256, il codice SH-4 tradotto nasce solo da quella
//! copia e le tracce prodotte dal runtime si confrontano con quelle di un
//! emulatore Flycast che ha eseguito lo stesso disco, stessa revisione.

use crate::disc::Disc;
use crate::game::Game;
use crate::sha256::sha256;

/// Copie note del programma: (sha256 di 1ST_READ.BIN, revisione, byte).
const KNOWN: &[(&str, &str, u32)] = &[(
    "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33",
    "sega-gt-eu-1.000",
    1_956_804,
)];

/// Formato delle tracce: una riga di intestazione e una riga per checkpoint.
pub const TRACE_FORMAT: &str = "segagt-trace/1";

/// Regione di RAM confrontata: 0x8C010000, primo MiB (codice e dati del gioco).
const RAM_BASE: usize = 0x1_0000;
const RAM_LEN: usize = 0x10_0000;

pub struct Program {
    pub data: Vec<u8>,
    pub sha256: String,
    pub revision: String,
}

impl Program {
    pub fn is_known(&self) -> bool {
        self.revision != "sconosciuta"
    }
}

/// Estrae 1ST_READ.BIN dal disco e lo identifica.
pub fn load(disc_path: &str) -> Result<Program, String> {
    let mut disc = Disc::open(disc_path).map_err(|e| format!("disco non aperto: {e}"))?;
    let entries = disc.list().map_err(|e| format!("filesystem non letto: {e}"))?;
    let main = disc
        .find(&entries, "1ST_READ.BIN")
        .ok_or_else(|| "1ST_READ.BIN non trovato sul disco".to_string())?;
    let data = disc
        .read_at(main.lba, main.size as usize)
        .map_err(|e| format!("estrazione fallita: {e}"))?;
    let hash = sha256(&data);
    let revision = KNOWN
        .iter()
        .find(|(sha, _, _)| *sha == hash)
        .map(|(_, rev, _)| *rev)
        .unwrap_or("sconosciuta");
    Ok(Program { data, sha256: hash, revision: revision.to_string() })
}

/// Stampa l'identità del disco e se il traduttore la riconosce.
pub fn report(disc_path: &str) {
    match load(disc_path) {
        Ok(p) => {
            println!("programma: 1ST_READ.BIN, {} byte", p.data.len());
            println!("sha256:    {}", p.sha256);
            println!("revisione: {}", p.revision);
            if p.is_known() {
                println!("stato:     copia riconosciuta, il traduttore può generare il modulo");
            } else {
                println!("stato:     copia non riconosciuta, nessuna traccia di riferimento valida");
            }
        }
        Err(e) => eprintln!("{e}"),
    }
}

/// L'impronta dei registri in un ordine fisso, riproducibile da Flycast.
fn regs_hash(cpu: &crate::dc::Cpu) -> String {
    let mut bytes = Vec::with_capacity(16 * 4 + 9 * 4);
    for v in cpu.r.iter() {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    for v in [cpu.pr, cpu.pc, cpu.sr, cpu.gbr, cpu.vbr, cpu.mach, cpu.macl, cpu.fpscr] {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    sha256(&bytes)
}

fn ram_hash(cpu: &crate::dc::Cpu) -> String {
    let end = (RAM_BASE + RAM_LEN).min(cpu.mem.ram.len());
    sha256(&cpu.mem.ram[RAM_BASE..end])
}

/// Esegue il gioco dall'avvio e restituisce le righe della traccia.
pub fn trace(disc_path: &str, steps: u64, every: u64) -> Result<Vec<String>, String> {
    let program = load(disc_path)?;
    let mut g = Game::boot(disc_path)?;
    let mut out = vec![format!(
        "{{\"format\":\"{}\",\"revision\":\"{}\",\"program_sha256\":\"{}\",\"steps\":\"{}\",\"every\":\"{}\"}}",
        TRACE_FORMAT, program.revision, program.sha256, steps, every
    )];
    let mut done = 0u64;
    while done < steps {
        let chunk = every.min(steps - done);
        g.run(chunk);
        done += chunk;
        out.push(format!(
            "{{\"step\":\"{}\",\"pc\":\"0x{:08x}\",\"regs\":\"{}\",\"ram\":\"{}\",\"frame\":\"{}\",\"bios\":\"{}\"}}",
            done,
            g.cpu.pc,
            regs_hash(&g.cpu),
            ram_hash(&g.cpu),
            g.cpu.mem.video.frame,
            g.bios.log.len()
        ));
        if g.stopped.is_some() {
            break;
        }
    }
    Ok(out)
}

/// Legge un campo stringa da una riga della traccia.
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\":\"");
    let start = line.find(&pat)? + pat.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

/// Confronta la traccia appena prodotta con quella di riferimento (Flycast
/// sulla stessa revisione). Restituisce il numero di checkpoint identici.
pub fn compare(expected: &[String], actual: &[String]) -> Result<usize, String> {
    let (Some(head_e), Some(head_a)) = (expected.first(), actual.first()) else {
        return Err("traccia vuota".to_string());
    };
    if field(head_e, "format") != Some(TRACE_FORMAT) {
        return Err("formato della traccia non riconosciuto".to_string());
    }
    let (rev_e, rev_a) = (field(head_e, "revision"), field(head_a, "revision"));
    let (sha_e, sha_a) = (field(head_e, "program_sha256"), field(head_a, "program_sha256"));
    if rev_e != rev_a || sha_e != sha_a {
        return Err(format!(
            "revisione diversa: riferimento {} / {}, disco {} / {}",
            rev_e.unwrap_or("?"),
            sha_e.unwrap_or("?"),
            rev_a.unwrap_or("?"),
            sha_a.unwrap_or("?")
        ));
    }
    let mut same = 0;
    for (i, exp) in expected.iter().enumerate().skip(1) {
        let Some(act) = actual.get(i) else {
            return Err(format!("la traccia si ferma al checkpoint {}", i - 1));
        };
        for key in ["step", "pc", "regs", "ram"] {
            let (e, a) = (field(exp, key), field(act, key));
            if e != a {
                return Err(format!(
                    "prima divergenza al checkpoint {}: {key} atteso {}, ottenuto {}",
                    i - 1,
                    e.unwrap_or("?"),
                    a.unwrap_or("?")
                ));
            }
        }
        same += 1;
    }
    Ok(same)
}

/// Il modulo del gioco compilato è stato generato da questa stessa copia?
pub fn module_stamp() -> Option<&'static str> {
    option_env!("SEGAGT_GAME_STAMP")
}

/// Avvisa se il modulo compilato non corrisponde al disco in uso.
pub fn check_module(program: &Program) {
    match module_stamp() {
        Some(stamp) if !stamp.is_empty() && stamp == program.sha256 => {}
        Some(stamp) if !stamp.is_empty() => eprintln!(
            "attenzione: il modulo compilato viene da un'altra copia ({}), non da questa; riesegui --prepare",
            &stamp[..stamp.len().min(12)]
        ),
        _ => eprintln!(
            "nessun modulo tradotto compilato: si esegue l'interprete. Esegui --prepare per generarlo da questa copia."
        ),
    }
}
