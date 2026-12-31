//! Mappa di memoria del Dreamcast.
//!
//! La RAM principale (16 MB) è visibile in tre finestre: 0x8C000000 (in cache),
//! 0xAC000000 (senza cache) e 0x0C000000 (specchio). La VRAM del PVR sta a
//! 0xA5000000 (texture) e 0xA6000000 (framebuffer), la RAM dell'AICA a
//! 0xA0800000. Tutto il resto è hardware: i registri vengono conservati, ma
//! gli accessi non ancora emulati vengono contati per sapere cosa manca.

include!("mem_part_01.rs");
include!("mem_part_02.rs");
include!("mem_part_03.rs");
include!("mem_part_04.rs");
include!("mem_part_05.rs");
include!("mem_part_06.rs");
