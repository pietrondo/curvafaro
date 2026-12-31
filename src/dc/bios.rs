// SPDX-License-Identifier: GPL-2.0-or-later
// Derivato da: flyinghead/flycast (https://github.com/flyinghead/flycast) - GPL-2.0 -
// payload del comando GD-ROM 0x28 (GDCC_GET_VERSION) in core/reios/gdrom_hle.cpp;
// bwalsh321/dc-recomp (src/machine/bios.cpp) - GPL-2.0 - conteggio byte trasferiti in status[2].
//! Chiamate di sistema del BIOS Dreamcast.
//!
//! Il BIOS vero riempie quattro vettori all'inizio della RAM con i puntatori ai
//! propri gestori; il gioco carica il puntatore e salta. Qui i vettori
//! puntano a un'area trappola: quando il programma ci arriva, l'esecuzione
//! passa a queste funzioni e ritorna all'indirizzo in PR.
//!
//! Riferimento: https://mc.pp.se/dc/syscalls.html

include!("bios_part_01.rs");
include!("bios_part_02.rs");
