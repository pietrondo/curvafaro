//! Modulo del gioco tradotto dal disco dell'utente.
//!
//! Non è nel progetto: `--prepare` lo scrive in `gen/generated.rs` e nei
//! moduli `gen/part_*.rs` leggendo la copia verificata del gioco. Senza modulo
//! il runtime usa l'interprete SH-4, così il programma resta compilabile.

#[cfg(segagt_game_module)]
include!("gen/generated.rs");

/// Nessun modulo tradotto compilato: si usa l'interprete.
#[cfg(not(segagt_game_module))]
pub fn lookup(_addr: u32) -> Option<fn(&mut crate::dc::Cpu)> {
    None
}
