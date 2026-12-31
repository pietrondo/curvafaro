//! Diagnostica rapida del boot: interprete SH-4, senza modulo AOT.
//!
//! Il binario principale impiega 24 minuti a compilare il modulo tradotto
//! (4400 moduli generati in src/gen). Per la diagnostica serve qualcosa che
//! si compila in pochi secondi: questo binario riusa le stesse sorgenti del
//! runtime eseguendo il codice del gioco con l'interprete.
//!
//! Un thread di guardia stampa ogni secondo dove si trova il boot: se il
//! guest smette di avanzare, si vede la fase in cui e' bloccato.

include!("diag_parts/diag_args.rs");
include!("diag_parts/diag_part_01.rs");
include!("diag_parts/diag_part_02.rs");
include!("diag_parts/diag_part_03.rs");
