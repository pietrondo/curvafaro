//! Generatore di codice Rust dal codice SH-4: è il cuore della ricompilazione
//! statica. Le istruzioni più frequenti diventano codice nativo in linea, le
//! altre chiamano l'esecutore dell'interprete, così il risultato è sempre
//! corretto anche dove la traduzione non è ancora specializzata.

include!("emit_part_01.rs");
include!("emit_part_02.rs");
