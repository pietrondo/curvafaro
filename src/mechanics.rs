//! I numeri del gioco letto dal programma originale.
//!
//! Il runtime esegue il codice SH-4 così com'è; questo comando legge dallo
//! stesso `1ST_READ.BIN` le opzioni, le tabelle e le costanti che quel codice
//! usa, e le stampa con il loro indirizzo. Serve a controllare il foglio
//! `MECHANICS.md` contro il disco invece che contro una stima.

/// Base di caricamento del programma (come la console).
const BASE: u32 = 0x8C01_0000;
/// Dimensione di un record di opzione: nome[16], tipo, puntatore, numero di
/// scelte, poi le scelte da 16 byte di etichetta + 4 di valore.
const OPTION_RECORD: u32 = 0x15C;

fn offset(program: &[u8], address: u32) -> Option<usize> {
    let off = address.checked_sub(BASE)? as usize;
    if off + 4 <= program.len() {
        Some(off)
    } else {
        None
    }
}

fn u32_at(program: &[u8], address: u32) -> Option<u32> {
    let off = offset(program, address)?;
    Some(u32::from_le_bytes([program[off], program[off + 1], program[off + 2], program[off + 3]]))
}

fn f32_at(program: &[u8], address: u32) -> Option<f32> {
    u32_at(program, address).map(f32::from_bits)
}

fn text(program: &[u8], address: u32, len: usize) -> String {
    let Some(off) = address.checked_sub(BASE).map(|o| o as usize) else {
        return String::new();
    };
    if off + len > program.len() {
        return String::new();
    }
    program[off..off + len]
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| if (0x20..0x7F).contains(b) { *b as char } else { ' ' })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Stampa un record di opzione: nome, tipo, puntatore, scelte o massimo.
fn option(program: &[u8], address: u32) {
    let name = text(program, address, 16);
    let Some(pointer) = u32_at(program, address + 0x14) else {
        println!("  0x{address:08x}  (fuori dal programma)");
        return;
    };
    let count = u32_at(program, address + 0x18).unwrap_or(0);
    if count == 0 {
        let max = u32_at(program, address + 0x1c + 0x10).unwrap_or(0);
        println!("  0x{address:08x}  {name:<15} numerica, massimo {max}, valore in RAM 0x{pointer:08x}");
        return;
    }
    let mut choices = Vec::new();
    for i in 0..count {
        let entry = address + 0x1c + i * 0x14;
        let label = text(program, entry, 16);
        let value = u32_at(program, entry + 0x10).unwrap_or(0);
        choices.push(format!("{label}={value}"));
    }
    println!("  0x{address:08x}  {name:<15} {count} scelte: {}", choices.join(" "));
}

fn table(program: &[u8], address: u32, count: u32, label: &str) {
    let mut values = Vec::new();
    for i in 0..count {
        match f32_at(program, address + i * 4) {
            Some(v) => values.push(format!("{v:.2}")),
            None => break,
        }
    }
    println!("  {label:<24} 0x{address:08x}  {}", values.join(" "));
}

fn constant(program: &[u8], address: u32, label: &str, unit: &str) {
    if let Some(v) = f32_at(program, address) {
        println!("  {label:<24} 0x{address:08x}  {v:.3} {unit}");
    }
}

/// Riferimento statico della sterzata, verificato dal proprietario sul binario:
/// il call site carica la tabella in r4 e il callee in r3, poi chiama con
/// r5=10 e r6=50. Il callee (0x8C02D0B4, letto in Deep mode) limita l'indice a
/// 10 e interpola linearmente con scala 1000; l'aritmetica esatta del divisore
/// resta da confermare a più velocità.
fn steering_call_site(program: &[u8]) {
    const CALL: u32 = 0x8C03_4930;
    const POOL_CALLEE: u32 = 0x8C03_4970;
    const POOL_TABLE: u32 = 0x8C03_4974;
    const EXPECTED_CALLEE: u32 = 0x8C02_D0B4;
    const EXPECTED_TABLE: u32 = 0x8C0D_CCC8;

    println!("\nSterzata: call site e riferimenti (verificati sul binario)");
    match (u32_at(program, POOL_TABLE), u32_at(program, POOL_CALLEE)) {
        (Some(table), Some(callee)) => {
            println!("  0x{CALL:08x}  MOV.L @(0x10,PC),R4 -> [0x{POOL_TABLE:08x}] = 0x{table:08x}");
            println!(
                "  0x{:08x}  MOV.L @(0x0F,PC),R3 -> [0x{POOL_CALLEE:08x}] = 0x{callee:08x}",
                CALL + 2
            );
            println!("  0x{:08x}  JSR @R3 (r5=10, r6=50 caricati subito prima)", CALL + 4);
            if table != EXPECTED_TABLE || callee != EXPECTED_CALLEE {
                println!("  ATTENZIONE: i puntatori non sono quelli attesi dal foglio");
            }
        }
        _ => println!("  riferimenti fuori dal programma"),
    }
    println!("  clamp e interpolazione letti in Deep mode su 0x8C02D0B4 (indice <= 10, lineare, scala 1000).");
    println!("  l'aritmetica esatta del divisore resta da confermare a più velocità in Flycast.");
}

/// Specifiche della vettura predefinita e del cambio.
///
/// Blocco di float a 0x8C0DD3B0: l'init a 0x8C02C11E carica il puntatore dalla
/// pool 0x8C02C1B8 e a 0x8C02C124 chiama 0x8C0CAF14, che copia il blocco nel
/// record da 0x180 byte per vettura a 0x8C2CA4C4. Gli stessi campi sono
/// stampati in debug dalle routine 0x8C086764 (parametri) e 0x8C086A3A
/// (curva di coppia: 24 bande da 9 float).
fn car_spec(program: &[u8]) {
    const SPEC: u32 = 0x8C0D_D3B0;
    const POOL: u32 = 0x8C02_C1B8;

    println!("\nVettura e cambio (blocco 0x{SPEC:08x}; puntatore in pool 0x{POOL:08x})");
    match u32_at(program, POOL) {
        Some(ptr) if ptr == SPEC => {
            println!("  0x8C02C11E  MOV.L @(0x26,PC),R2 -> [0x{POOL:08x}] = 0x{ptr:08x}");
            println!("  0x8C02C124  JSR @R3 -> 0x8C0CAF14 (copia a blocchi: blocco -> record 0x8C2CA4C4)");
        }
        other => println!("  ATTENZIONE: [0x{POOL:08x}] = {other:?}, atteso 0x{SPEC:08x}"),
    }

    // Campi letti dal blocco, nell'ordine in cui stanno in memoria.
    for (off, label, unit) in [
        (0x00u32, "peso", "kg"),
        (0x04, "lunghezza", "m"),
        (0x08, "larghezza", "m"),
        (0x0C, "altezza", "m"),
        (0x10, "passo", "m"),
        (0x14, "bilanciamento ant.", ""),
        (0x18, "bilanciamento post.", ""),
    ] {
        constant(program, SPEC + off, label, unit);
    }

    println!("  cambio (offset dal blocco)");
    for (off, label, unit) in [
        (0x50u32, "campo 0x50 (MaxPower?)", ""),
        (0x54, "giri limite?", "rpm"),
        (0x58, "zona rossa?", "rpm"),
        (0x5C, "giri massimi?", "rpm"),
        (0x60, "minimo?", "rpm"),
        (0x64, "numero marce", ""),
        (0x68, "rapporto finale", ""),
        (0x6C, "retromarcia", ""),
        (0x70, "campo 0x70", ""),
    ] {
        constant(program, SPEC + off, label, unit);
    }
    let mut ratios = Vec::new();
    for i in 0..7 {
        if let Some(v) = f32_at(program, SPEC + 0x74 + i * 4) {
            ratios.push(format!("{v:.3}"));
        }
    }
    println!("  {:24} 0x{:08x}  {}", "rapporti 1..7", SPEC + 0x74, ratios.join(" "));

    let mut shift = Vec::new();
    for i in 0..7 {
        if let (Some(a), Some(b)) = (
            f32_at(program, SPEC + 0x90 + i * 8),
            f32_at(program, SPEC + 0x94 + i * 8),
        ) {
            shift.push(format!("{a:.0}/{b:.0}"));
        }
    }
    println!("  {:24} 0x{:08x}  {}", "cambiata (giri)", SPEC + 0x90, shift.join(" "));
}

/// Elenca ciò che il codice originale usa, con gli indirizzi da cui viene.
pub fn report(program: &[u8]) {
    println!(
        "Meccaniche lette da 1ST_READ.BIN ({} byte, sha256 {})",
        program.len(),
        crate::sha256::sha256(program)
    );

    println!("\nOpzioni (record 0x{OPTION_RECORD:x}, iniziali in 0x8c010cbe)");
    // Tutte le opzioni del menu, nell'ordine in cui stanno nel programma.
    let mut address = 0x8C0D_AF18;
    while let Some(kind) = u32_at(program, address + 0x10) {
        let pointer = u32_at(program, address + 0x14).unwrap_or(0);
        let plausible = kind == 4 && (0x8C00_0000..0x8C40_0000).contains(&pointer);
        if !plausible || text(program, address, 16).len() < 2 {
            break;
        }
        option(program, address);
        address += OPTION_RECORD;
    }

    println!("\nTabelle (float, 4 byte ciascuno)");
    table(program, 0x8C0D_D040, 12, "aderenza per superficie");
    table(program, 0x8C0D_CDC0, 11, "sensibilità al carico");
    table(program, 0x8C0D_CD40, 21, "curva di carico ruota");
    table(program, 0x8C0D_D118, 10, "attrito contro i muri");
    table(program, 0x8C0D_CCC8, 11, "velocità di sterzata");

    steering_call_site(program);

    println!("\nCostanti (lette dal pool del codice che le usa)");
    constant(program, 0x8C02_DF70, "resistenza aerodinamica", "(rho/g)");
    constant(program, 0x8C02_DF88, "kit aerodinamico", "x");
    constant(program, 0x8C02_E03C, "vettura di serie", "x");
    constant(program, 0x8C02_E040, "deriva laterale", "x");
    constant(program, 0x8C02_E048, "centro di pressione Z", "m");
    constant(program, 0x8C03_07DC, "aderenza asfalto", "mu");

    car_spec(program);

    println!("\nPredefiniti scritti all'avvio da 0x8c010cbe");
    println!("  RACE TYPE 0 (00(SINGLE)), TOTAL LAPS 2, COURSE 0, 6 vetture in griglia");
    println!("  (TOTAL LAPS: 0x8c010ce6 mov #2,r3; 0x8c010ce8 mov.l @(0x38,pc),r1 = 0x8c2546cc; 0x8c010cea mov.l r3,@r1)");
}
