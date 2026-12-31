fn collect_files(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if matches!(
                name.as_str(),
                ".git" | "target" | "dist" | ".godot" | "shots" | ".codegraph" | "graphify-out" | "recompdata"
            ) {
                continue;
            }
            collect_files(root, &p, out);
        } else {
            out.push(rel_path(root, &p));
        }
    }
}

fn is_forbidden(path: &str) -> Option<&'static str> {
    const EXTS: &[&str] = &[
        "nrg", "gdi", "cdi", "chd", "iso", "bin", "dat", "raw", "elf", "gdr", "cue", "mdf",
        "mds", "7z", "rar", "zip",
    ];
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name == "dc_boot.bin" || name == "dc_flash.bin" {
        return Some("BIOS o flash della console");
    }
    if let Some(ext) = name.rsplit('.').next() {
        if EXTS.contains(&ext) {
            return Some("dump o archivio: estensione non ammessa");
        }
    }
    if lower.starts_with("src/gen/part_")
        || lower == "src/gen/generated.rs"
        || lower == "src/gen/stamp.txt"
        || lower.contains("godot-remake")
    {
        return Some("codice generato dal gioco o remake Godot");
    }
    None
}

/// Controllo prima della pubblicazione: l'albero deve contenere solo i file
/// dell'elenco esplicito, nessun dump, nessun asset, nessun modulo generato;
/// se c'e' un repository git, nessun file vietato deve comparire nella storia.
fn audit_release(root_arg: &str) {
    let root = std::path::Path::new(root_arg);
    println!("controllo di pubblicazione in {}", root.display());
    let mut problems: Vec<String> = Vec::new();

    let allow_path = root.join("RELEASE-ALLOWLIST.txt");
    let allow_text = match std::fs::read_to_string(&allow_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("elenco RELEASE-ALLOWLIST.txt non letto: {e}");
            std::process::exit(1);
        }
    };
    let mut allowed: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for line in allow_text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        allowed.insert(line.replace('\\', "/"));
    }

    let mut files = Vec::new();
    collect_files(root, root, &mut files);
    files.sort();

    for f in &files {
        if let Some(why) = is_forbidden(f) {
            problems.push(format!("vietato ({why}): {f}"));
        } else if !allowed.contains(f) {
            problems.push(format!("non nell'elenco dei file ammessi: {f}"));
        }
    }
    for a in &allowed {
        if !root.join(a).is_file() {
            problems.push(format!("ammesso ma assente: {a}"));
        }
    }

    let git_dir = root.join(".git");
    if git_dir.is_dir() {
        match std::process::Command::new("git")
            .args(["-C", root_arg, "log", "--all", "--pretty=format:", "--name-only"])
            .output()
        {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
                for line in text.lines() {
                    let line = line.trim().replace('\\', "/");
                    if line.is_empty() || !seen.insert(line.clone()) {
                        continue;
                    }
                    if let Some(why) = is_forbidden(&line) {
                        problems.push(format!("nella storia git ({why}): {line}"));
                    } else if !allowed.contains(&line) {
                        problems.push(format!("nella storia git, non ammesso: {line}"));
                    }
                }
            }
            Ok(out) => problems.push(format!(
                "git log non riuscito ({})",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(e) => problems.push(format!("git non avviato: {e}")),
        }
    } else {
        println!("  git: nessun repository qui (storia da controllare nel clone di release)");
    }

    if problems.is_empty() {
        println!("  {} file, tutti ammessi, nessun dump o modulo generato", files.len());
        println!("PUBBLICAZIONE CONSENTITA dal controllo dei file.");
    } else {
        for p in &problems {
            println!("  - {p}");
        }
        println!("PUBBLICAZIONE BLOCCATA: {} problemi.", problems.len());
        std::process::exit(1);
    }
}

fn main() {
    dc::cpu::register_aot_lookup(gen::lookup);
    let args: Vec<String> = std::env::args().collect();
    let disc = arg_value(&args, "--disc").unwrap_or_else(default_disc);
    let started = Instant::now();

    if args.get(1).map(String::as_str) == Some("--launcher-prepare") {
        let result = match arg_value(&args, "--disc") {
            Some(path) => launcher::prepare(&path),
            None => Err("wrong-input game Choose your own European Sega GT .nrg disc image.".to_owned()),
        };
        if let Err(message) = result {
            println!("{message}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--probe-disc") {
        probe_disc(&disc);
        return;
    }
    if args.iter().any(|a| a == "--verify-disc") {
        if !verify::report(&disc) {
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--mechanics") {
        match load_program(&disc) {
            Some(data) => mechanics::report(&data),
            None => eprintln!("programma non caricato"),
        }
        return;
    }
    if args.iter().any(|a| a == "--audit-release") {
        let root = arg_value(&args, "--audit-release")
            .filter(|v| !v.starts_with("--"))
            .unwrap_or_else(|| ".".to_string());
        audit_release(&root);
        return;
    }
    if args.iter().any(|a| a == "--prepare") {
        let max: usize = arg_value(&args, "--max").and_then(|m| m.parse().ok()).unwrap_or(20000);
        prepare(&disc, max, arg_value(&args, "--functions").as_deref());
        return;
    }
    if let Some(path) = arg_value(&args, "--check-native-trace") {
        check_trace(&disc, &path, true);
        return;
    }
    if let Some(path) = arg_value(&args, "--check-trace") {
        check_trace(&disc, &path, false);
        return;
    }
    if let Some(n) = arg_value(&args, "--native-trace") {
        let steps: u64 = n.parse().unwrap_or(5_000_000);
        let every: u64 = arg_value(&args, "--every").and_then(|e| e.parse().ok()).unwrap_or(200_000);
        trace_to_file(&disc, steps, every, arg_value(&args, "--trace-out").as_deref(), true);
        return;
    }
    if let Some(n) = arg_value(&args, "--trace") {
        let steps: u64 = n.parse().unwrap_or(5_000_000);
        let every: u64 = arg_value(&args, "--every").and_then(|e| e.parse().ok()).unwrap_or(200_000);
        trace_to_file(&disc, steps, every, arg_value(&args, "--trace-out").as_deref(), false);
        return;
    }
    if let Some(tsv) = arg_value(&args, "--decode-check-insns") {
        decode_check_insns(&disc, &tsv);
        return;
    }
    if let Some(addr) = arg_value(&args, "--disasm") {
        let a = u32::from_str_radix(addr.trim_start_matches("0x"), 16).unwrap_or(0x8C01_0000);
        let count: u32 = arg_value(&args, "--count").and_then(|c| c.parse().ok()).unwrap_or(32);
        disasm(&disc, a, count);
        return;
    }
    if args.iter().any(|a| a == "--scan-thunks") {
        scan_thunks(&disc);
        return;
    }
    if let Some(steps) = arg_value(&args, "--boot") {
        let n: u64 = steps.parse().unwrap_or(5_000_000);
        let watch = arg_value(&args, "--watch")
            .and_then(|w| u32::from_str_radix(w.trim_start_matches("0x"), 16).ok());
        let dump = arg_value(&args, "--dump").and_then(|spec| {
            let (a, len) = spec.split_once(':')?;
            Some((
                u32::from_str_radix(a.trim_start_matches("0x"), 16).ok()?,
                u32::from_str_radix(len.trim_start_matches("0x"), 16).ok()?,
            ))
        });
        let start_after: Vec<u64> = arg_values(&args, "--start-after")
            .into_iter()
            .filter_map(|v| v.parse().ok())
            .collect();
        let presses: Vec<boot::ScriptInput> = arg_values(&args, "--press")
            .into_iter()
            .filter_map(|v| boot::parse_press_spec(&v))
            .collect();
        let snaps: Vec<(u64, String)> = arg_values(&args, "--snap")
            .into_iter()
            .filter_map(|v| boot::parse_snap_spec(&v))
            .collect();
        let frame = arg_value(&args, "--frame");
        boot::diagnostic_scripted(
            &disc,
            n,
            watch,
            dump,
            args.iter().any(|a| a == "--native"),
            args.iter().any(|a| a == "--hw"),
            arg_value(&args, "--bp").and_then(|w| u32::from_str_radix(w.trim_start_matches("0x"), 16).ok()),
            args.iter().any(|a| a == "--start"),
            arg_value(&args, "--buttons").and_then(|b| u16::from_str_radix(b.trim_start_matches("0x"), 16).ok()).unwrap_or(0),
            &start_after,
            &presses,
            &snaps,
            frame.as_deref(),
        );
        return;
    }
    let seeds = arg_value(&args, "--functions");
    if let Some(out) = arg_value(&args, "--translate") {
        let max: usize = arg_value(&args, "--max").and_then(|m| m.parse().ok()).unwrap_or(300);
        translate(&disc, &out, max, seeds.as_deref());
        return;
    }
    if let Some(n) = arg_value(&args, "--diff-test") {
        let samples: usize = n.parse().unwrap_or(10);
        diff_test(&disc, samples, seeds.as_deref());
        return;
    }

    let screenshot = arg_value(&args, "--screenshot");
    let self_test = arg_value(&args, "--self-test");
    let use_native_window = args.iter().any(|a| a == "--native-window")
        || (gen::is_compiled() && screenshot.is_none() && self_test.is_none());
    run_app(
        &disc,
        screenshot,
        arg_value(&args, "--frame"),
        self_test,
        use_native_window,
    );
    println!("tempo totale: {:?}", started.elapsed());
}
