//! Il modulo del gioco non fa parte del progetto: viene generato sul PC del
//! giocatore dalla sua copia con `--prepare`. Questo script dice solo se il
//! modulo è presente e da quale copia è stato generato.

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/gen/generated.rs");
    println!("cargo:rerun-if-changed=src/gen/stamp.txt");
    println!("cargo:rustc-check-cfg=cfg(segagt_game_module)");

    if Path::new("src/gen/generated.rs").is_file() {
        println!("cargo:rustc-cfg=segagt_game_module");
    }
    let stamp = std::fs::read_to_string("src/gen/stamp.txt").unwrap_or_default();
    println!("cargo:rustc-env=SEGAGT_GAME_STAMP={}", stamp.trim());
}
