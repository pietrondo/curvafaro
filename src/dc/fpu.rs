//! Istruzioni in virgola mobile dello SH-4.
//!
//! Il banco dei registri FR0-FR15 dipende da FPSCR.FR; la matrice di FTRV sta
//! sempre nel banco XF. In precisione doppia (FPSCR.PR) le operazioni usano le
//! coppie DRn = FR2n (parola bassa) + FR2n+1 (parola alta).

include!("fpu_part_01.rs");
include!("fpu_part_02.rs");
