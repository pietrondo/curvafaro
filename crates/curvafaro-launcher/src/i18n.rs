//! UI translations (English and Italian).

pub fn is_italian(lang: &str) -> bool {
    lang.trim().to_ascii_lowercase().starts_with("it")
}

pub fn t(lang: &str, key: &str) -> &'static str {
    let it = is_italian(lang);
    match key {
        "title" => "Curvafaro",
        "tagline" => {
            if it {
                "Sega GT (Dreamcast) — ricompilazione statica in Rust"
            } else {
                "Sega GT (Dreamcast) — static recompilation in Rust"
            }
        }
        "language" => {
            if it { "Lingua" } else { "Language" }
        }
        "disc_heading" => {
            if it {
                "Copia del disco (.nrg)"
            } else {
                "Disc image (.nrg)"
            }
        }
        "disc_hint" => r"C:\...\Sega GT.nrg",
        "browse" => {
            if it { "Sfoglia..." } else { "Browse..." }
        }
        "play" => {
            if it { "Avvia Sega GT" } else { "Play Sega GT" }
        }
        "verify" => {
            if it { "Verifica disco" } else { "Verify disc" }
        }
        "prepare" => {
            if it { "Traduci e compila" } else { "Translate & build" }
        }
        "open_saves" => {
            if it { "Cartella salvataggi" } else { "Open Saves" }
        }
        "open_logs" => {
            if it { "Cartella log" } else { "Open Logs" }
        }
        "settings_heading" => {
            if it { "Opzioni" } else { "Settings" }
        }
        "backend" => {
            if it { "Motore" } else { "Runtime" }
        }
        "backend_auto" => {
            if it { "Automatico (AOT se pronto, altrimenti anteprima)" } else { "Auto (Native AOT if ready, else preview)" }
        }
        "backend_native" => {
            if it { "AOT nativo (segagt)" } else { "Native AOT (segagt)" }
        }
        "backend_interp" => {
            if it { "Anteprima interprete (diag --window)" } else { "Interpreter preview (diag --window)" }
        }
        "resolution" => {
            if it { "Risoluzione" } else { "Resolution" }
        }
        "screen_mode" => {
            if it { "Finestra" } else { "Display" }
        }
        "windowed" => {
            if it { "Finestra" } else { "Windowed" }
        }
        "fullscreen" => {
            if it { "Schermo intero" } else { "Fullscreen" }
        }
        "log_heading" => {
            if it { "Registro attività" } else { "Activity log" }
        }
        "status_ready" => {
            if it { "Pronto. Seleziona Sega GT.nrg e premi Avvia o Verifica." } else { "Ready. Select Sega GT.nrg and click Play or Verify." }
        }
        "status_busy" => {
            if it { "Operazione in corso..." } else { "Working..." }
        }
        "picker_title" => {
            if it { "Scegli il disco Sega GT (.nrg)" } else { "Choose Sega GT disc image (.nrg)" }
        }
        "picker_up" => {
            if it { "Su" } else { "Up" }
        }
        "picker_close" => {
            if it { "Chiudi" } else { "Close" }
        }
        "controls_hint" => {
            if it {
                "Comandi finestra: Invio = START, Z/Spazio = A, X = B, Frecce = D-Pad"
            } else {
                "Window controls: Enter = START, Z/Space = A, X = B, Arrows = D-Pad"
            }
        }
        "wrong_copy" => {
            if it {
                "Scegli la tua immagine disco europea verificata di Sega GT (.nrg)."
            } else {
                "Choose your own verified European Sega GT .nrg disc image."
            }
        }
        "missing_disc" => {
            if it {
                "Immagine disco non trovata. Seleziona un file .nrg valido."
            } else {
                "Disc image not found. Select a valid .nrg file."
            }
        }
        _ => "",
    }
}
