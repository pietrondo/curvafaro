// SPDX-License-Identifier: GPL-2.0-or-later
// Derivato da: flyinghead/flycast (https://github.com/flyinghead/flycast) - GPL-2.0 -
// codifica delle istruzioni ARM7TDMI e spazio di indirizzamento dell'ARM7.
//! Derivato anche da: bwalsh321/dc-recomp (https://github.com/bwalsh321/dc-recomp) -
//! GPL-2.0 - campi del CPSR nella MSR, vettore del FIQ e indirizzo di ritorno,
//! ripristino del CPSR dal SPSR con LDM e PC (S=1) e banchi di registro FIQ.
//! Interprete ARM7TDMI in modalita' ARM: serve per il programma del suono
//! Sega che il gioco copia nella wave memory dell'AICA.
//!
//! Copre il sottoinsieme usato da quel programma: elaborazione dati
//! (immediati e registri, con shift), load/store (byte, halfword, word, con
//! pre/post indicizzamento), trasferimenti multipli, branch (B, BL, BX),
//! moltiplicazioni, MRS/MSR. Un'istruzione non riconosciuta ferma l'ARM7 e
//! viene contata.

include!("arm7_part_01.rs");
include!("arm7_part_02.rs");
include!("arm7_part_03.rs");
