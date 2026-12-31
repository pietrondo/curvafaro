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
                "Copia del disco (.nrg o .cdi)"
            } else {
                "Disc image (.nrg or .cdi)"
            }
        }
        "disc_hint" => r"C:\...\Sega GT.nrg  |  Sega GT (Europe)[DCP].cdi",
        "required_files_heading" => {
            if it {
                "File necessari (2 copie europee verificate)"
            } else {
                "Required files (2 verified European copies)"
            }
        }
        "required_files_body" => {
            if it {
                "Nessun asset SEGA o BIOS Dreamcast è incluso. Porta una delle due copie europee verificate:\n\
                 • Opzione 1 (.nrg): Sega GT.nrg — CRC32 d362ad72 | SHA-256 7b4e3c00...2fe175b (1ST_READ.BIN: 8a6f6340...e22fb33)\n\
                 • Opzione 2 (.cdi): Sega GT (Europe)[DCP].cdi — CRC32 93455a1d | SHA-256 d0567c86...894a6e3 (1ST_READ.BIN: f09d576d...b57d6c)\n\
                 Per compilare l'AOT nativo in locale non serve installare nulla: se Rust manca, Curvafaro scarica automaticamente una toolchain portatile (~250 MB, senza diritti di amministratore)."
            } else {
                "No SEGA assets or Dreamcast BIOS are bundled. Provide one of the two verified European copies:\n\
                 • Option 1 (.nrg): Sega GT.nrg — CRC32 d362ad72 | SHA-256 7b4e3c00...2fe175b (1ST_READ.BIN: 8a6f6340...e22fb33)\n\
                 • Option 2 (.cdi): Sega GT (Europe)[DCP].cdi — CRC32 93455a1d | SHA-256 d0567c86...894a6e3 (1ST_READ.BIN: f09d576d...b57d6c)\n\
                 Zero prerequisites required: if Rust is not installed, Curvafaro downloads a self-contained portable toolchain (~250 MB, no admin rights, no Visual Studio needed) automatically."
            }
        }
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
        "install_rust" => {
            if it {
                "Installa la toolchain Rust portatile se manca"
            } else {
                "Install portable Rust toolchain if missing"
            }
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
            if it {
                "Automatico (AOT nativo — compila se mancante/obsoleto)"
            } else {
                "Auto (Native AOT — auto-builds if missing/outdated)"
            }
        }
        "backend_native" => {
            if it { "AOT nativo (segagt)" } else { "Native AOT (segagt)" }
        }
        "backend_interp" => {
            if it {
                "Anteprima interprete (diag — build rapida coerente)"
            } else {
                "Interpreter preview (diag — fast coherent build)"
            }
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
        "renderer" => {
            if it { "Grafica" } else { "Renderer" }
        }
        "renderer_gpu" => {
            if it { "GPU Hardware (D3D11)" } else { "GPU Hardware (D3D11)" }
        }
        "renderer_cpu" => {
            if it { "CPU Software" } else { "CPU Software" }
        }
        "internal_scale" => {
            if it { "Risoluzione 3D" } else { "Internal 3D" }
        }
        "upscaler" => {
            if it { "Upscaling" } else { "Upscaler" }
        }
        "log_heading" => {
            if it { "Registro attività" } else { "Activity log" }
        }
        "copy_log" => {
            if it { "Copia log" } else { "Copy log" }
        }
        "copied" => {
            if it { "Copiato!" } else { "Copied!" }
        }
        "status_ready" => {
            if it { "Pronto. Seleziona Sega GT.nrg o Sega GT (Europe)[DCP].cdi e premi Avvia o Verifica." } else { "Ready. Select Sega GT.nrg or Sega GT (Europe)[DCP].cdi and click Play or Verify." }
        }
        "status_busy" => {
            if it { "Operazione in corso..." } else { "Working..." }
        }
        "picker_title" => {
            if it { "Scegli il disco Sega GT (.nrg o .cdi)" } else { "Choose Sega GT disc image (.nrg or .cdi)" }
        }
        "picker_up" => {
            if it { "Su" } else { "Up" }
        }
        "picker_close" => {
            if it { "Chiudi" } else { "Close" }
        }
        "controls_hint" => {
            if it {
                "Comandi: F9 = Impostazioni GPU/Upscaling/Audio, Invio = START, Z/Spazio = A, X = B, Frecce/Gamepad = Guida"
            } else {
                "Controls: F9 = GPU/Upscaling/Audio Settings, Enter = START, Z/Space = A, X = B, Arrows/Gamepad = Drive"
            }
        }
        "wrong_copy" => {
            if it {
                "Scegli una copia europea verificata di Sega GT (.nrg o Sega GT (Europe)[DCP].cdi)."
            } else {
                "Choose a verified European Sega GT disc image (.nrg or Sega GT (Europe)[DCP].cdi)."
            }
        }
        "missing_disc" => {
            if it {
                "Immagine disco non trovata. Seleziona un file .nrg o .cdi valido."
            } else {
                "Disc image not found. Select a valid .nrg or .cdi file."
            }
        }
        _ => "",
    }
}
