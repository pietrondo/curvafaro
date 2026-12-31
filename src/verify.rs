//! Verifica della copia del gioco e confronto delle tracce di esecuzione.
//!
//! Modello (come nel riferimento Voldorium): la copia dell'utente viene
//! identificata con SHA-256, il codice SH-4 tradotto nasce solo da quella
//! copia e le tracce prodotte dal runtime si confrontano con quelle di un
//! emulatore Flycast che ha eseguito lo stesso disco, stessa revisione.

use crate::disc::Disc;
use crate::game::Game;
use crate::sha256::sha256;

/// Verified SHA-256 of `1ST_READ.BIN` from the European 1.000 `.nrg` image.
pub const PAL_NRG_SHA256: &str =
    "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33";
/// Verified SHA-256 of `1ST_READ.BIN` from `Sega GT (Europe)[DCP].cdi`.
/// Identical SH-4 code to `PAL_NRG_SHA256` (differs only in the 3-byte PVD FAD literal at 0x8c1bb9c8).
pub const PAL_CDI_DCP_SHA256: &str =
    "f09d576d96e55eb94711de902ef250d01f779a0c62f7fe8b5b0bc8ab15b57d6c";

/// Copie note del programma: (sha256 di 1ST_READ.BIN, revisione, byte).
const KNOWN: &[(&str, &str, u32)] = &[
    (PAL_NRG_SHA256, "sega-gt-eu-1.000", 1_956_804),
    (PAL_CDI_DCP_SHA256, "sega-gt-eu-1.000-cdi-dcp", 1_956_804),
];

/// Maps code-identical verified PAL copies onto the canonical `functions.extra` manifest key.
pub fn manifest_code_sha256(sha256: &str) -> &str {
    if sha256 == PAL_CDI_DCP_SHA256 {
        PAL_NRG_SHA256
    } else {
        sha256
    }
}

/// Formato delle tracce: una riga di intestazione e una riga per checkpoint.
pub const TRACE_FORMAT: &str = "segagt-trace/2";

/// Regione di RAM confrontata: 0x8C010000, primo MiB (codice e dati del gioco).
const RAM_BASE: usize = 0x1_0000;
const RAM_LEN: usize = 0x10_0000;

pub struct Program {
    pub data: Vec<u8>,
    pub sha256: String,
    pub layout_sha256: String,
    pub revision: String,
}

impl Program {
    pub fn is_known(&self) -> bool {
        self.revision != "sconosciuta"
    }
}

/// Known revision id for a verified `1ST_READ.BIN` SHA-256, if supported.
pub fn known_revision(sha256: &str) -> Option<&'static str> {
    KNOWN
        .iter()
        .find(|(sha, _, _)| *sha == sha256)
        .map(|(_, rev, _)| *rev)
}

/// Estrae 1ST_READ.BIN dal disco e lo identifica.
pub fn load(disc_path: &str) -> Result<Program, String> {
    let mut disc = Disc::open(disc_path).map_err(|e| format!("disco non aperto: {e}"))?;
    let entries = disc.list().map_err(|e| format!("filesystem non letto: {e}"))?;
    let mut layout = String::new();
    let mut ordered: Vec<_> = entries.iter().collect();
    ordered.sort_by(|a, b| a.path.cmp(&b.path));
    for entry in ordered {
        layout.push_str(&format!("{}\t{}\t{}\t{}\n", entry.path, entry.lba, entry.size, entry.is_dir));
    }
    let layout_sha256 = sha256(layout.as_bytes());
    let main = disc
        .find(&entries, "1ST_READ.BIN")
        .ok_or_else(|| "1ST_READ.BIN non trovato sul disco".to_string())?;
    let data = disc
        .read_at(main.lba, main.size as usize)
        .map_err(|e| format!("estrazione fallita: {e}"))?;
    let hash = sha256(&data);
    let revision = known_revision(&hash).unwrap_or("sconosciuta");
    Ok(Program { data, sha256: hash, layout_sha256, revision: revision.to_string() })
}

/// Stampa l'identità del disco e se il traduttore la riconosce.
/// Returns true only for a readable, verified copy.
pub fn report(disc_path: &str) -> bool {
    match load(disc_path) {
        Ok(p) => {
            println!("programma: 1ST_READ.BIN, {} byte", p.data.len());
            println!("sha256:    {}", p.sha256);
            println!("revisione: {}", p.revision);
            if p.is_known() {
                println!("stato:     copia riconosciuta, il traduttore può generare il modulo");
                true
            } else {
                println!("stato:     copia non riconosciuta, nessuna traccia di riferimento valida");
                false
            }
        }
        Err(e) => {
            eprintln!("{e}");
            false
        }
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
    trace_mode(disc_path, steps, every, false)
}

/// Esegue esclusivamente il modulo tradotto compilato, se è della stessa copia.
pub fn trace_native(disc_path: &str, steps: u64, every: u64) -> Result<Vec<String>, String> {
    trace_mode(disc_path, steps, every, true)
}

fn trace_mode(disc_path: &str, steps: u64, every: u64, native: bool) -> Result<Vec<String>, String> {
    let program = load(disc_path)?;
    let module_linked = crate::gen::is_compiled();
    let stamp = module_stamp();
    let stamp_matches = validate_native_stamp(module_linked, stamp, &program.sha256).is_ok();
    let mut g = Game::boot(disc_path)?;
    g.idle_skip = false;
    let mut out = vec![format!(
        "{{\"format\":\"{}\",\"source\":\"{}\",\"revision\":\"{}\",\"program_sha256\":\"{}\",\"disc_layout_sha256\":\"{}\",\"mode\":\"{}\",\"aot_module_linked\":\"{}\",\"aot_stamp_match\":\"{}\",\"aot_stamp\":\"{}\",\"steps\":\"{}\",\"every\":\"{}\",\"checkpoint_origin\":\"boot\"}}",
        TRACE_FORMAT,
        if native { "runtime-aot" } else { "runtime-interpreter" },
        program.revision,
        program.sha256,
        program.layout_sha256,
        if native { "native" } else { "interpreter-diagnostic" },
        module_linked,
        stamp_matches,
        stamp.unwrap_or("missing"),
        steps,
        every
    )];
    if native && !stamp_matches {
        g.stopped = Some(validate_native_stamp(module_linked, stamp, &program.sha256).unwrap_err());
    }
    let mut done = 0u64;
    let mut event_cursor = 0usize;
    while done < steps && g.stopped.is_none() {
        let chunk = every.max(1).min(steps - done);
        if native {
            g.run_native(chunk);
        } else {
            g.run(chunk);
        }
        done = g.cpu.steps;
        while event_cursor < g.events.len() {
            let event = &g.events[event_cursor];
            out.push(format!(
                "{{\"type\":\"event\",\"seq\":\"{}\",\"step\":\"{}\",\"kind\":\"{}\",\"detail\":\"{}\"}}",
                event_cursor,
                event.instruction,
                event.kind,
                json_escape(&event.detail)
            ));
            event_cursor += 1;
        }
        let first = g.events.first();
        out.push(format!(
            "{{\"type\":\"checkpoint\",\"step\":\"{}\",\"pc\":\"0x{:08x}\",\"regs\":\"{}\",\"ram\":\"{}\",\"frame\":\"{}\",\"bios\":\"{}\",\"event_count\":\"{}\",\"first_event_step\":\"{}\",\"first_event_kind\":\"{}\",\"first_event_detail\":\"{}\"}}",
            done,
            g.cpu.pc,
            regs_hash(&g.cpu),
            ram_hash(&g.cpu),
            g.cpu.mem.video.frame,
            g.bios.log.len(),
            g.events.len(),
            first.map(|e| e.instruction.to_string()).unwrap_or_default(),
            first.map(|e| e.kind).unwrap_or(""),
            first.map(|e| json_escape(&e.detail)).unwrap_or_default()
        ));
    }
    let sectors = successful_gdrom_sectors(&g.bios.log);
    let first = g.events.first();
    let stop = g.stopped.as_deref().unwrap_or("instruction budget reached");
    out.push(format!(
        "{{\"type\":\"final\",\"instructions\":\"{}\",\"pc\":\"0x{:08x}\",\"frame\":\"{}\",\"gdrom_sectors\":\"{}\",\"native_blocks\":\"{}\",\"stop_reason\":\"{}\",\"first_event_step\":\"{}\",\"first_event_kind\":\"{}\",\"first_event_detail\":\"{}\",\"flycast_first_divergence\":\"unavailable without a same-hash same-layout Flycast event trace\",\"event_coverage\":\"ordered BIOS and delivered IRQ events only; PVR and Maple events are not instrumented\"}}",
        g.cpu.steps,
        g.cpu.pc,
        g.cpu.mem.video.frame,
        sectors,
        g.native_blocks,
        json_escape(stop),
        first.map(|e| e.instruction.to_string()).unwrap_or_default(),
        first.map(|e| e.kind).unwrap_or(""),
        first.map(|e| json_escape(&e.detail)).unwrap_or_default()
    ));
    Ok(out)
}

fn json_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

fn successful_gdrom_sectors(log: &[String]) -> u64 {
    log.iter()
        .filter_map(|line| line.split_once("GDROM READ ok:")?.1.split_once('(')?.1.split_once(" settori")?.0.parse::<u64>().ok())
        .sum()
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
    if field(head_e, "format") != Some(TRACE_FORMAT) || field(head_a, "format") != Some(TRACE_FORMAT) {
        return Err("trace schema v2 required on both sides".to_string());
    }
    let (rev_e, rev_a) = (field(head_e, "revision"), field(head_a, "revision"));
    let (sha_e, sha_a) = (field(head_e, "program_sha256"), field(head_a, "program_sha256"));
    let (layout_e, layout_a) = (field(head_e, "disc_layout_sha256"), field(head_a, "disc_layout_sha256"));
    if rev_e != rev_a || sha_e != sha_a || layout_e != layout_a {
        return Err(format!(
            "source mismatch (revision/hash/layout): reference {}/{}/{}; current {}/{}/{}",
            rev_e.unwrap_or("?"), sha_e.unwrap_or("?"), layout_e.unwrap_or("?"),
            rev_a.unwrap_or("?"), sha_a.unwrap_or("?"), layout_a.unwrap_or("?")
        ));
    }
    let (Some(expected_mode), Some(actual_mode)) = (field(head_e, "mode"), field(head_a, "mode")) else {
        return Err("trace execution mode must be present in both headers".to_string());
    };
    let expected_source = field(head_e, "source");
    let actual_source = field(head_a, "source");
    if expected_source != Some("flycast") {
        return Err("reference trace must explicitly identify source=flycast".to_string());
    }
    let source_matches_mode = matches!((actual_source, actual_mode),
        (Some("runtime-aot"), "native") | (Some("runtime-interpreter"), "interpreter-diagnostic"));
    if !source_matches_mode {
        return Err("current trace must explicitly identify a runtime source consistent with its execution mode".to_string());
    }
    if expected_mode != "flycast" {
        return Err(format!("Flycast reference must use mode=flycast, got {expected_mode}"));
    }
    for key in ["steps", "every", "checkpoint_origin"] {
        let (Some(expected_value), Some(actual_value)) = (field(head_e, key), field(head_a, key)) else {
            return Err(format!("same-budget comparison requires {key} in both trace headers"));
        };
        if expected_value != actual_value {
            return Err(format!("trace run mismatch: {key} reference {expected_value}, current {actual_value}"));
        }
    }
    if field(head_a, "mode") == Some("native") {
        if field(head_a, "aot_module_linked") != Some("true") || field(head_a, "aot_stamp_match") != Some("true") {
            return Err("native comparison refused: no compiled AOT module stamped for this 1ST_READ.BIN".to_string());
        }
        let final_line = actual.iter().find(|line| field(line, "type") == Some("final"));
        if final_line.and_then(|line| field(line, "native_blocks")).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) == 0 {
            return Err("native comparison refused: no translated guest block executed".to_string());
        }
    }

    let exp_events: Vec<_> = expected.iter().filter(|line| field(line, "type") == Some("event")).collect();
    let act_events: Vec<_> = actual.iter().filter(|line| field(line, "type") == Some("event")).collect();
    for i in 0..exp_events.len().max(act_events.len()) {
        let (Some(exp), Some(act)) = (exp_events.get(i), act_events.get(i)) else {
            return Err(format!("first event divergence: event #{i} exists on only one side"));
        };
        for key in ["step", "kind", "detail"] {
            if field(exp, key) != field(act, key) {
                return Err(format!(
                    "first event divergence at event #{i}: {key} reference {}, current {}",
                    field(exp, key).unwrap_or("?"), field(act, key).unwrap_or("?")
                ));
            }
        }
    }

    let exp_checkpoints: Vec<_> = expected.iter().filter(|line| field(line, "type") == Some("checkpoint")).collect();
    let act_checkpoints: Vec<_> = actual.iter().filter(|line| field(line, "type") == Some("checkpoint")).collect();
    if exp_checkpoints.is_empty() || act_checkpoints.is_empty() {
        return Err("trace comparison requires at least one checkpoint on both sides".to_string());
    }
    let mut same = 0;
    for i in 0..exp_checkpoints.len().max(act_checkpoints.len()) {
        let (Some(exp), Some(act)) = (exp_checkpoints.get(i), act_checkpoints.get(i)) else {
            return Err(format!("trace is missing checkpoint #{i}"));
        };
        for key in ["step", "pc", "regs", "ram", "frame"] {
            if field(exp, key) != field(act, key) {
                return Err(format!(
                    "first state divergence at checkpoint #{i}: {key} reference {}, current {}",
                    field(exp, key).unwrap_or("?"), field(act, key).unwrap_or("?")
                ));
            }
        }
        same += 1;
    }
    let (Some(exp), Some(act)) = (
        expected.iter().find(|line| field(line, "type") == Some("final")),
        actual.iter().find(|line| field(line, "type") == Some("final")),
    ) else {
        return Err("trace comparison requires a final boot record on both sides".to_string());
    };
    for (side, header, final_record) in [("reference", head_e, exp), ("current", head_a, act)] {
        let requested = field(header, "steps").and_then(|v| v.parse::<u64>().ok());
        let completed = field(final_record, "instructions").and_then(|v| v.parse::<u64>().ok());
        let stop_reason = field(final_record, "stop_reason");
        if requested.is_none() || completed.is_none() || completed < requested {
            return Err(format!("partial trace on {side}: instruction budget was not reached"));
        }
        if stop_reason != Some("instruction budget reached") {
            return Err(format!("partial trace on {side}: stopped before the requested budget ({})", stop_reason.unwrap_or("missing stop reason")));
        }
    }
    {
        for key in ["instructions", "pc", "frame", "gdrom_sectors"] {
            if field(exp, key) != field(act, key) {
                return Err(format!("final boot divergence: {key} reference {}, current {}", field(exp, key).unwrap_or("?"), field(act, key).unwrap_or("?")));
            }
        }
    }
    Ok(same)
}

#[cfg(test)]
mod tests {
    use super::{compare, known_revision, report, successful_gdrom_sectors, validate_native_stamp};

    #[test]
    fn report_fails_for_missing_or_unknown_copies() {
        let missing = std::env::temp_dir().join(format!("segagt-missing-{}.nrg", std::process::id()));
        let _ = std::fs::remove_file(&missing);
        assert!(!report(missing.to_str().unwrap()));
        assert!(known_revision("not-a-known-sha").is_none());
    }

    #[test]
    fn native_trace_requires_compiled_module_with_matching_disc_stamp() {
        assert!(validate_native_stamp(false, None, "disc-hash").is_err());
        assert!(validate_native_stamp(true, None, "disc-hash").is_err());
        assert!(validate_native_stamp(true, Some("other-hash"), "disc-hash").is_err());
        assert!(validate_native_stamp(true, Some("disc-hash"), "disc-hash").is_ok());
    }

    #[test]
    fn successful_sector_count_uses_successful_gdrom_reads_only() {
        let log = vec![
            "GDROM READ ok: FAD 0x32185 (2 settori) -> 0x8c010000".to_string(),
            "GDROM READ fallita a LBA 4: error".to_string(),
        ];
        assert_eq!(successful_gdrom_sectors(&log), 2);
    }

    #[test]
    fn comparison_rejects_different_disc_layouts() {
        let expected = vec![r#"{"format":"segagt-trace/2","revision":"PAL","program_sha256":"sha","disc_layout_sha256":"layout-a"}"#.to_string()];
        let actual = vec![r#"{"format":"segagt-trace/2","revision":"PAL","program_sha256":"sha","disc_layout_sha256":"layout-b"}"#.to_string()];
        assert!(compare(&expected, &actual).unwrap_err().contains("source mismatch"));
    }

    #[test]
    fn comparison_names_first_different_event() {
        let expected = r#"{"format":"segagt-trace/2","source":"flycast","revision":"PAL","program_sha256":"sha","disc_layout_sha256":"layout","mode":"flycast","steps":"100","every":"10","checkpoint_origin":"boot"}"#.to_string();
        let actual = r#"{"format":"segagt-trace/2","source":"runtime-interpreter","revision":"PAL","program_sha256":"sha","disc_layout_sha256":"layout","mode":"interpreter-diagnostic","steps":"100","every":"10","checkpoint_origin":"boot"}"#.to_string();
        let expected = vec![expected, r#"{"type":"event","step":"8","kind":"irq","detail":"INTEVT 0x400"}"#.to_string()];
        let actual = vec![actual, r#"{"type":"event","step":"8","kind":"irq","detail":"INTEVT 0x600"}"#.to_string()];
        assert!(compare(&expected, &actual).unwrap_err().contains("first event divergence"));
    }

    #[test]
    fn comparison_rejects_different_instruction_budgets() {
        let expected = vec![r#"{"format":"segagt-trace/2","source":"flycast","revision":"PAL","program_sha256":"sha","disc_layout_sha256":"layout","mode":"flycast","steps":"100","every":"10","checkpoint_origin":"boot"}"#.to_string()];
        let actual = vec![r#"{"format":"segagt-trace/2","source":"runtime-interpreter","revision":"PAL","program_sha256":"sha","disc_layout_sha256":"layout","mode":"interpreter-diagnostic","steps":"200","every":"10","checkpoint_origin":"boot"}"#.to_string()];
        assert!(compare(&expected, &actual).unwrap_err().contains("trace run mismatch"));
    }

    #[test]
    fn comparison_rejects_runtime_source_inconsistent_with_mode() {
        let expected = r#"{"format":"segagt-trace/2","source":"flycast","revision":"PAL","program_sha256":"sha","disc_layout_sha256":"layout","steps":"100","every":"10","checkpoint_origin":"boot","mode":"flycast"}"#.to_string();
        let actual = r#"{"format":"segagt-trace/2","source":"runtime-aot","revision":"PAL","program_sha256":"sha","disc_layout_sha256":"layout","steps":"100","every":"10","checkpoint_origin":"boot","mode":"interpreter-diagnostic"}"#.to_string();
        assert!(compare(&[expected], &[actual]).unwrap_err().contains("source consistent"));
    }

    #[test]
    fn comparison_rejects_runtime_trace_masquerading_as_flycast() {
        let header = r#"{"format":"segagt-trace/2","source":"runtime-interpreter","revision":"PAL","program_sha256":"sha","disc_layout_sha256":"layout","mode":"interpreter-diagnostic","steps":"100","every":"10","checkpoint_origin":"boot"}"#.to_string();
        assert!(compare(&[header.clone()], &[header]).unwrap_err().contains("source=flycast"));
    }
}

fn validate_native_stamp(is_compiled: bool, stamp: Option<&str>, expected: &str) -> Result<(), String> {
    if !is_compiled {
        return Err("native trace unavailable: translated game module was not compiled".to_string());
    }
    match stamp {
        Some(stamp) if stamp == expected => Ok(()),
        Some(stamp) => Err(format!(
            "native trace refused: compiled game module stamp {} does not match disc {}",
            &stamp[..stamp.len().min(12)],
            &expected[..expected.len().min(12)]
        )),
        None => Err("native trace unavailable: compiled game module has no disc stamp".to_string()),
    }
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
