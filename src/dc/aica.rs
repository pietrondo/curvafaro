// SPDX-License-Identifier: GPL-2.0-or-later
// Derivato da: flyinghead/flycast (https://github.com/flyinghead/flycast) - GPL-2.0 -
// mappa dei registri AICA, semantica dei timer, degli interrupt e del DMA interno.
//! Registri dell'AICA: timer, interrupt, DMA interno e mailbox con l'ARM7.
//!
//! La mappa dei registri e' quella di Flycast (core/hw/aica/aica.h): timer
//! A/B/C a 0x2890, interrupt della CPU a 0x289C-0x28B0, interrupt della SH4 a
//! 0x28B4-0x28BC, DMA interno a 0x2880-0x288C, reset dell'ARM7 a 0x2C00 e
//! mailbox L/M a 0x2D00.

include!("aica_part_01.rs");
include!("aica_part_02.rs");
include!("aica_part_03.rs");
