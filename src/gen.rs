//! Modulo del gioco tradotto dal disco dell'utente.
//!
//! Non è nel progetto: `--prepare` lo scrive in `gen/generated.rs` e nei
//! moduli `gen/part_*.rs` leggendo la copia verificata del gioco. Senza modulo
//! il runtime usa l'interprete SH-4, così il programma resta compilabile.

#[cfg(segagt_game_module)]
include!("gen/generated.rs");

/// Whether a generated game module was compiled into this executable.
#[cfg(segagt_game_module)]
pub const fn is_compiled() -> bool { true }

/// No translated module is compiled; interpreter fallback is available only
/// through the explicit interpreted runner, never through run_native.
#[cfg(not(segagt_game_module))]
pub const fn is_compiled() -> bool { false }

#[cfg(not(segagt_game_module))]
pub fn lookup(_addr: u32) -> Option<fn(&mut crate::dc::Cpu)> {
    None
}

#[cfg(not(segagt_game_module))]
pub fn p1_table() -> &'static [Option<fn(&mut crate::dc::Cpu)>] {
    &[]
}
