//! Lettore del disco: NRG (Nero) che contiene l'area dati ad alta densità di un
//! GD-ROM Dreamcast, con filesystem ISO9660.
//!
//! Geometria dei settori verificata sul disco "Sega GT.nrg":
//! settore da 2336 byte, 8 byte di subheader, 2048 byte di dati utili.

include!("disc_part_01.rs");
include!("disc_part_02.rs");
include!("disc_part_03.rs");
