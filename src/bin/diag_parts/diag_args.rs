struct DiagOptions {
    disc: String,
    frame: Option<String>,
    dumps: Vec<String>,
    watch: Option<u32>,
    start: bool,
    start_after: Vec<u64>,
    presses: Vec<ScriptInput>,
    snaps: Vec<(u64, String)>,
    static_disasm: Option<String>,
    static_xrefs: Option<String>,
    dumps_after: Vec<String>,
    print_state: bool,
    ta_tail: Option<usize>,
    window_mode: bool,
    aot_audit: bool,
    max_functions: usize,
    steps: u64,
}

fn parse_diag_options() -> DiagOptions {
    let args: Vec<String> = std::env::args().collect();
    let mut disc = String::new();
    let mut frame: Option<String> = None;
    let mut dumps: Vec<String> = Vec::new();
    let mut watch: Option<u32> = None;
    let mut start = false;
    let mut start_after: Vec<u64> = Vec::new();
    let mut presses: Vec<ScriptInput> = Vec::new();
    let mut snaps: Vec<(u64, String)> = Vec::new();
    let mut static_disasm: Option<String> = None;
    let mut static_xrefs: Option<String> = None;
    let mut dumps_after: Vec<String> = Vec::new();
    let mut print_state = false;
    let mut ta_tail: Option<usize> = None;
    let mut window_mode = false;
    let mut aot_audit = false;
    let mut max_functions: usize = 6500;
    let mut steps: u64 = 4_000_000;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--disc" => {
                disc = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--boot" => {
                steps = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(steps);
                i += 2;
            }
            "--frame" => {
                frame = args.get(i + 1).cloned();
                i += 2;
            }
            "--start" => {
                start = true;
                i += 1;
            }
            "--start-after" => {
                if let Some(at) = args.get(i + 1).and_then(|v| v.parse().ok()) {
                    start_after.push(at);
                }
                i += 2;
            }
            "--press" => {
                if let Some(ev) = args.get(i + 1).and_then(|v| parse_press_spec(v)) {
                    presses.push(ev);
                } else {
                    eprintln!("--press richiede <step>:<button>[:<duration>]");
                    std::process::exit(2);
                }
                i += 2;
            }
            "--snap" => {
                if let Some(sp) = args.get(i + 1).and_then(|v| parse_snap_spec(v)) {
                    snaps.push(sp);
                } else {
                    eprintln!("--snap richiede <step>:<path>");
                    std::process::exit(2);
                }
                i += 2;
            }
            "--static-disasm" => {
                let Some(spec) = args.get(i + 1).filter(|value| !value.starts_with("--")) else {
                    eprintln!("--static-disasm richiede indirizzo[:lunghezza]");
                    std::process::exit(2);
                };
                static_disasm = Some(spec.clone());
                i += 2;
            }
            "--static-xrefs" => {
                let Some(target) = args.get(i + 1).filter(|value| !value.starts_with("--")) else {
                    eprintln!("--static-xrefs richiede un indirizzo");
                    std::process::exit(2);
                };
                static_xrefs = Some(target.clone());
                i += 2;
            }
            "--dump-after" => {
                if let Some(spec) = args.get(i + 1) {
                    dumps_after.push(spec.clone());
                }
                i += 2;
            }
            "--ta-tail" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("--ta-tail richiede un conteggio di pacchetti");
                    std::process::exit(2);
                };
                let Ok(count) = value.parse() else {
                    eprintln!("--ta-tail richiede un conteggio di pacchetti valido");
                    std::process::exit(2);
                };
                ta_tail = Some(count);
                i += 2;
            }
            "--state" => {
                print_state = true;
                i += 1;
            }
            "--window" => {
                window_mode = true;
                i += 1;
            }
            "--aot-audit" => {
                aot_audit = true;
                i += 1;
            }
            "--max" => {
                max_functions = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(max_functions);
                i += 2;
            }
            "--dump" => {
                if let Some(spec) = args.get(i + 1) {
                    dumps.push(spec.clone());
                }
                i += 2;
            }
            "--watch" => {
                let spec = args.get(i + 1).cloned().unwrap_or_default();
                watch = u32::from_str_radix(spec.trim_start_matches("0x"), 16).ok();
                i += 2;
            }
            _ => i += 1,
        }
    }
    if disc.is_empty() {
        eprintln!("serve --disc <percorso del disco>");
        std::process::exit(1);
    }
    if static_disasm.is_some() && static_xrefs.is_some() {
        eprintln!("--static-disasm e --static-xrefs non si possono combinare");
        std::process::exit(2);
    }
    DiagOptions {
        disc,
        frame,
        dumps,
        watch,
        start,
        start_after,
        presses,
        snaps,
        static_disasm,
        static_xrefs,
        dumps_after,
        print_state,
        ta_tail,
        window_mode,
        aot_audit,
        max_functions,
        steps,
    }
}
