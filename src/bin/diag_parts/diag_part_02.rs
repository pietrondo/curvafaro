#[allow(unused_mut)]
fn main() {
    let DiagOptions {
        mut disc,
        mut frame,
        mut dumps,
        mut watch,
        mut start,
        mut start_after,
        mut presses,
        mut snaps,
        mut static_disasm,
        mut static_xrefs,
        mut dumps_after,
        mut print_state,
        mut ta_tail,
        mut window_mode,
        mut aot_audit,
        mut max_functions,
        mut steps,
    } = parse_diag_options();
    let started = std::time::Instant::now();
    let begin = started;
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let pc = game::LAST_PC.load(std::sync::atomic::Ordering::Relaxed);
        let stage = game::LAST_STAGE.load(std::sync::atomic::Ordering::Relaxed);
        eprintln!(
            "[guardia] {:.0}s pc=0x{:08x} fase={} ({})",
            begin.elapsed().as_secs_f64(),
            pc,
            stage,
            stage_name(stage)
        );
    });
    if let Some(spec) = static_disasm {
        let Ok(mut g) = game::Game::boot(&disc) else {
            eprintln!("disco non aperto");
            std::process::exit(1);
        };
        let (addr_s, len_s) = spec.split_once(':').unwrap_or((spec.as_str(), "64"));
        let addr = u32::from_str_radix(addr_s.trim_start_matches("0x"), 16).unwrap_or(0);
        let len = u32::from_str_radix(len_s.trim_start_matches("0x"), 16).unwrap_or(64);
        disasm(&mut g, addr, len);
        for spec in &dumps {
            let (addr_s, len_s) = spec.split_once(':').unwrap_or((spec.as_str(), "100"));
            let addr = u32::from_str_radix(addr_s.trim_start_matches("0x"), 16).unwrap_or(0);
            let len = u32::from_str_radix(len_s.trim_start_matches("0x"), 16).unwrap_or(256);
            dump_ram(&mut g, addr, len);
        }
        return;
    }
    if let Some(spec) = static_xrefs {
        let Ok(mut g) = game::Game::boot(&disc) else {
            eprintln!("disco non aperto");
            std::process::exit(1);
        };
        let Ok(target) = u32::from_str_radix(spec.trim_start_matches("0x"), 16) else {
            eprintln!("indirizzo non valido per --static-xrefs: {spec}");
            std::process::exit(2);
        };
        let mut found = 0;
        for pc in (0x8C01_0000u32..0x8C1E_0000).step_by(2) {
            let raw = u16::from_le_bytes([g.cpu.mem.read8(pc), g.cpu.mem.read8(pc + 1)]);
            if raw & 0xF000 == 0xD000 {
                let literal = ((pc.wrapping_add(4)) & !3).wrapping_add(((raw & 0xFF) as u32) * 4);
                if g.cpu.mem.read32(literal) == target {
                    let register = (raw >> 8) & 0xF;
                    let call = (pc.wrapping_add(2)..pc.wrapping_add(0x22))
                        .step_by(2)
                        .find(|at| {
                            let next = u16::from_le_bytes([
                                g.cpu.mem.read8(*at),
                                g.cpu.mem.read8(at.wrapping_add(1)),
                            ]);
                            next & 0xF0FF == 0x400B && (next >> 8) & 0xF == register
                        });
                    if let Some(call_pc) = call {
                        println!(
                            "candidate: 0x{pc:08x} loads 0x{target:08x} into R{register}; 0x{call_pc:08x} has a nearby JSR @R{register} (control flow not verified)"
                        );
                    } else {
                        println!(
                            "0x{pc:08x}: MOV.L @(PC,disp),R{register} loads 0x{target:08x} from 0x{literal:08x}"
                        );
                    }
                    found += 1;
                }
            }
            if raw & 0xF000 == 0xB000 {
                let disp = (((raw & 0x0FFF) as i16) << 4) >> 4;
                let destination = pc.wrapping_add(4).wrapping_add((disp as i32 * 2) as u32);
                if destination == target {
                    println!("0x{pc:08x}: BSR 0x{target:08x}");
                    found += 1;
                }
            }
        }
        if found == 0 {
            println!("nessun riferimento statico diretto a 0x{target:08x}");
        }
        return;
    }
    let disasm_spec = std::env::var("DIAG_DISASM").ok();
    let needs_post_run = print_state
        || !dumps_after.is_empty()
        || !start_after.is_empty()
        || !presses.is_empty()
        || !snaps.is_empty()
        || ta_tail.is_some()
        || aot_audit;
    if let Some(spec) = disasm_spec.as_deref().filter(|_| start_after.is_empty()) {
        let Ok(mut g) = game::Game::boot(&disc) else {
            eprintln!("disco non aperto");
            std::process::exit(1);
        };
        g.watch = watch;
        g.run(steps);
        // Piu' tratti separati da virgola: codice e chiamante nella stessa
        // esecuzione, per non pagare due boot.
        for part in spec.split(',') {
            let (addr_s, len_s) = part.trim().split_once(':').unwrap_or((part.trim(), "64"));
            let addr = u32::from_str_radix(addr_s.trim_start_matches("0x"), 16).unwrap_or(0);
            let len = u32::from_str_radix(len_s.trim_start_matches("0x"), 16).unwrap_or(64);
            disasm(&mut g, addr, len);
        }
        for spec in &dumps {
            let (addr_s, len_s) = spec.split_once(':').unwrap_or((spec.as_str(), "100"));
            let addr = u32::from_str_radix(addr_s.trim_start_matches("0x"), 16).unwrap_or(0);
            let len = u32::from_str_radix(len_s.trim_start_matches("0x"), 16).unwrap_or(256);
            dump_ram(&mut g, addr, len);
        }
        print_watch(&g);
        return;
    }
    if !dumps.is_empty() && !needs_post_run {
        let Ok(mut g) = game::Game::boot(&disc) else {
            eprintln!("disco non aperto");
            std::process::exit(1);
        };
        g.watch = watch;
        g.run(steps);
        for spec in &dumps {
            let (addr_s, len_s) = spec.split_once(':').unwrap_or((spec.as_str(), "100"));
            let addr = u32::from_str_radix(addr_s.trim_start_matches("0x"), 16).unwrap_or(0);
            let len = u32::from_str_radix(len_s.trim_start_matches("0x"), 16).unwrap_or(256);
            dump_ram(&mut g, addr, len);
        }
        print_watch(&g);
        return;
    }
    if window_mode {
        let Ok(mut g) = game::Game::boot(&disc) else {
            eprintln!("disco non aperto");
            std::process::exit(1);
        };
        let (win_w, win_h) = match std::env::var("SEGAGT_RESOLUTION").ok().as_deref() {
            Some("640x480") => (640, 480),
            Some("1280x720") => (1280, 720),
            Some("1920x1080") => (1920, 1080),
            _ => (960, 720),
        };
        let Some(mut w) = win::Window::open("Curvafaro - Sega GT", win_w, win_h, false) else {
            eprintln!("finestra non creata");
            std::process::exit(1);
        };
        let data_dir = std::env::var_os("RECOMPLAUNCHER_DATA")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("APPDATA")
                    .or_else(|| std::env::var_os("XDG_DATA_HOME"))
                    .map(|base| std::path::PathBuf::from(base).join("curvafaro"))
            })
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let mut settings_overlay = settings::SettingsOverlay::load(&data_dir);
        let mut audio_out = audio::Output::open();
        let mut gpu = match gpu::GpuRenderer::for_hwnd(w.raw_hwnd(), win_w as u32, win_h as u32) {
            Ok(r) => {
                eprintln!(
                    "GPU backend: {} ({}, {} MB VRAM, DLSS: {})",
                    gpu::GpuBackend::info(&r).backend,
                    gpu::GpuBackend::info(&r).adapter_name,
                    gpu::GpuBackend::info(&r).vram_mb,
                    gpu::GpuBackend::info(&r).dlss.label()
                );
                Some(r)
            }
            Err(err) => {
                eprintln!("GPU init skipped ({err}); using CPU software renderer.");
                None
            }
        };
        let gpu_probe_info = gpu
            .as_ref()
            .map(|r| gpu::GpuBackend::info(r).clone())
            .unwrap_or_else(gpu::GpuRenderer::probe_info);

        const SETTINGS_INPUT_KEYS: [i32; 17] = [
            0x78, 0x1B, 0x25, 0x27, 0x26, 0x28, 0x0D, // F9, Escape, arrows, Enter
            0x5A, 0x20, 0x58, 0x08, 0x41, 0x53, 0x57, 0xA1, 0x51, 0xA0, // Maple bindings
        ];
        let mut previous_escape_down = false;
        let mut suppress_held_keys = [false; SETTINGS_INPUT_KEYS.len()];
        let frame_budget = std::time::Duration::from_micros(16_667);
        let mut fps_mark = std::time::Instant::now();
        let mut fps_frames = 0u32;
        let mut fps_display = 0.0f64;

        loop {
            let frame_start = std::time::Instant::now();
            if w.pump() {
                break;
            }
            let was_open = settings_overlay.is_open();
            let down = SETTINGS_INPUT_KEYS.map(win::key_down);
            let escape_pressed = down[1] && !previous_escape_down;
            previous_escape_down = down[1];
            settings_overlay.update(std::array::from_fn(|i| down[i]));
            let menu_active = was_open || settings_overlay.is_open();
            if menu_active {
                for (blocked, is_down) in suppress_held_keys.iter_mut().zip(down) {
                    *blocked |= is_down;
                }
            } else {
                for (blocked, is_down) in suppress_held_keys.iter_mut().zip(down) {
                    if !is_down {
                        *blocked = false;
                    }
                }
            }
            let settings_blocked_frame = menu_active || suppress_held_keys.iter().any(|b| *b);
            if settings_overlay.is_open() && !was_open {
                g.cpu.mem.pad = dc::mem::Pad::new();
            }
            if !settings_blocked_frame && escape_pressed {
                break;
            }

            w.set_fullscreen(settings_overlay.config.fullscreen);
            let use_gpu = gpu.is_some()
                && settings_overlay.config.renderer == settings::RendererMode::GpuD3D11;
            g.cpu.mem.gpu_scene_only = use_gpu;

            if !settings_blocked_frame {
                win::poll_pad_from_input(
                    &mut g.cpu.mem.pad,
                    settings_overlay.config.gamepad_enabled,
                    settings_overlay.config.deadzone_pct,
                );
                g.run(4_000_000);
                if let Some(out) = audio_out.as_mut() {
                    let gain = audio::gain_for(
                        settings_overlay.config.master_volume,
                        settings_overlay.config.mute,
                    );
                    if !g.cpu.mem.aica_regs.out.is_empty() {
                        out.push(&g.cpu.mem.aica_regs.out, gain);
                        g.cpu.mem.aica_regs.out.clear();
                    }
                    out.pace(100);
                } else {
                    g.cpu.mem.aica_regs.out.clear();
                }
            }

            fps_frames += 1;
            let fps_dt = fps_mark.elapsed().as_secs_f64();
            if fps_dt >= 0.5 {
                fps_display = fps_frames as f64 / fps_dt;
                fps_frames = 0;
                fps_mark = std::time::Instant::now();
            }

            let hud = settings::RuntimeHudInfo {
                fps: fps_display,
                tris: g.cpu.mem.last_ta_scene.as_ref().map(|s| s.stats.tris).unwrap_or(0),
                vmu_reads: g.cpu.mem.vmu.reads,
                vmu_writes: g.cpu.mem.vmu.writes,
                gpu_active: use_gpu,
                gpu_info: Some(gpu_probe_info.clone()),
            };

            let mut presented_gpu = false;
            if use_gpu {
                if let Some(renderer) = gpu.as_mut() {
                    let cfg = settings_overlay.config.present_config();
                    let ov_buf = settings_overlay.render_argb_overlay_cached(&hud);
                    let ov_layer = ov_buf.as_ref().map(|(pixels, ow, oh, _)| gpu::OverlayLayer {
                        pixels,
                        width: *ow,
                        height: *oh,
                    });
                    let res = if let Some(scene) = g.cpu.mem.last_ta_scene.as_ref().filter(|s| !s.batches.is_empty()) {
                        gpu::GpuBackend::present_scene(renderer, scene, &cfg, ov_layer)
                    } else if let Some(f) = &g.frame {
                        gpu::GpuBackend::present_framebuffer(renderer, &f.pixels, f.width, f.height, &cfg, ov_layer)
                    } else {
                        Ok(())
                    };
                    if res.is_ok() {
                        presented_gpu = true;
                    }
                }
            }

            if !presented_gpu {
                let needs_overlay = settings_overlay.is_open() || settings_overlay.config.show_fps;
                if let Some(f) = &g.frame {
                    if needs_overlay {
                        if let Some(mut overlay_canvas) = canvas::Canvas::new(f.width as i32, f.height as i32) {
                            settings_overlay.draw_over(
                                &mut overlay_canvas,
                                &f.pixels,
                                f.width as i32,
                                f.height as i32,
                                &hud,
                            );
                            w.present(&overlay_canvas.pixels(), f.width as i32, f.height as i32);
                        } else {
                            w.present(&f.pixels, f.width as i32, f.height as i32);
                        }
                    } else {
                        w.present(&f.pixels, f.width as i32, f.height as i32);
                    }
                }
            }

            let backend_tag = if presented_gpu {
                format!(
                    "GPU {} {}",
                    settings_overlay.config.internal_scale.short_label(),
                    settings::upscaler_label(settings_overlay.config.upscaler)
                )
            } else {
                "CPU SW".to_owned()
            };
            w.set_title(&format!(
                "Curvafaro - Sega GT | {} | {:.1} fps | F9 Settings | frame {} | {}M instr | PC 0x{:08x}",
                backend_tag,
                fps_display,
                g.cpu.mem.video.frame,
                g.cpu.steps / 1_000_000,
                g.cpu.pc
            ));
            if let Some(why) = &g.stopped {
                eprintln!("fermato: {why}");
                break;
            }
            if settings_overlay.config.frame_limit_60 && !presented_gpu {
                if let Some(rem) = frame_budget.checked_sub(frame_start.elapsed()) {
                    std::thread::sleep(rem);
                }
            }
        }
        return;
    }
    if frame.is_none() && !needs_post_run {
        boot::diagnostic(&disc, steps, watch, None, false, true, None, start, 0, &start_after, None);
        return;
    }
    let Ok(mut g) = game::Game::boot(&disc) else {
        eprintln!("disco non aperto");
        std::process::exit(1);
    };
    if aot_audit {
        match build_aot_audit(&disc, max_functions) {
            Ok(audit) => g.aot_audit = Some(audit),
            Err(e) => {
                eprintln!("aot-audit non inizializzato: {e}");
                std::process::exit(1);
            }
        }
    }
    g.watch = watch;
    if start {
        g.cpu.mem.pad.buttons |= 0x08;
    }
    for at in start_after {
        presses.push(ScriptInput {
            at,
            duration: 15_000_000,
            buttons: 0x0008,
            rtrig: 0,
            ltrig: 0,
        });
    }
    if !presses.is_empty() || !snaps.is_empty() {
        #[derive(Clone)]
        enum Ev {
            Down(u16, u8, u8),
            Up(u16, u8, u8),
            Snap(String),
        }
        let mut timeline: Vec<(u64, u8, Ev)> = Vec::new();
        for p in &presses {
            let start_at = p.at.min(steps);
            let end_at = p.at.saturating_add(p.duration).min(steps);
            timeline.push((start_at, 0, Ev::Down(p.buttons, p.rtrig, p.ltrig)));
            timeline.push((end_at, 1, Ev::Up(p.buttons, p.rtrig, p.ltrig)));
        }
        for (at, path) in &snaps {
            timeline.push(((*at).min(steps), 2, Ev::Snap(path.clone())));
        }
        timeline.sort_by_key(|(at, ord, _)| (*at, *ord));
        let mut done = 0u64;
        for (at, _, ev) in timeline {
            if g.stopped.is_some() || (done >= steps && at > done) {
                break;
            }
            if at > done {
                g.run(at - done);
                done = at;
            }
            if g.stopped.is_some() {
                break;
            }
            match ev {
                Ev::Down(btns, rt, lt) => {
                    g.cpu.mem.pad.buttons |= btns;
                    if rt > 0 {
                        g.cpu.mem.pad.right_trigger = rt;
                    }
                    if lt > 0 {
                        g.cpu.mem.pad.left_trigger = lt;
                    }
                }
                Ev::Up(btns, rt, lt) => {
                    g.cpu.mem.pad.buttons &= !btns;
                    if rt > 0 {
                        g.cpu.mem.pad.right_trigger = 0;
                    }
                    if lt > 0 {
                        g.cpu.mem.pad.left_trigger = 0;
                    }
                }
                Ev::Snap(path) => {
                    let rs = g.cpu.mem.last_render_stats;
                    match &g.frame {
                        Some(f) => {
                            let _ = png::save(&path, f.width, f.height, &f.pixels);
                            println!(
                                "[snap @{done}] {path} ({}x{}) render={} polys={} tris={} tex={} bad={} gdrom={}",
                                f.width, f.height, g.cpu.mem.render_count, rs.polys, rs.tris, rs.textures, rs.bad_params, g.bios.gdrom_reads
                            );
                        }
                        None => println!("[snap @{done}] {path}: nessun frame (render={})", g.cpu.mem.render_count),
                    }
                }
            }
        }
        if done < steps && g.stopped.is_none() {
            g.run(steps - done);
        }
    } else {
        g.run(steps);
    }
    for line in g.status_lines() {
        println!("{line}");
    }
    let rs = g.cpu.mem.last_render_stats;
    println!(
        "SQ flushes={} | PVR2 render={} last={{polys={} sprites={} tris={} culled={} textures={} bad={}}} | TA dma={} pkgs={} | YUV dma={} cnt={} | AICA key_ons={}",
        g.cpu.mem.sq_flush_count,
        g.cpu.mem.render_count,
        rs.polys,
        rs.sprites,
        rs.tris,
        rs.culled,
        rs.textures,
        rs.bad_params,
        g.cpu.mem.ta_dma_count,
        g.cpu.mem.stat_ta_pkgs,
        g.cpu.mem.ta_yuv_dma_count,
        g.cpu.mem.yuv_tex_cnt,
        g.cpu.mem.aica_regs.key_ons
    );
    println!(
        "GDROM reads={} sectors={} cmds={:?} r7={:?} | aica_irq={} istext=0x{:x} maple_dma={} vmu_r={} vmu_w={}",
        g.bios.gdrom_reads,
        g.bios.gdrom_sectors,
        g.bios.gdrom_cmd_counts,
        g.bios.gdrom_r7_counts,
        g.cpu.mem.aica_irq_count,
        g.cpu.mem.istext,
        g.cpu.mem.maple_dma_count,
        g.cpu.mem.vmu.reads,
        g.cpu.mem.vmu.writes
    );
    println!(
        "PVR display cfg=0x{:08x} addr1=0x{:08x} size=0x{:08x}",
        g.cpu.mem.read32(0xA05F_8044),
        g.cpu.mem.read32(0xA05F_8050),
        g.cpu.mem.read32(0xA05F_805C)
    );
    if print_state {
        println!("HW: {}", g.cpu.mem.diag_hw_summary());
        println!("SH-4 registers: {:?}", g.cpu.r);
        println!("SH-4 PR=0x{:08x} SR=0x{:08x} GBR=0x{:08x}", g.cpu.pr, g.cpu.sr, g.cpu.gbr);
        println!(
            "recent PCs: {}",
            g.recent.iter().map(|pc| format!("0x{pc:08x}")).collect::<Vec<_>>().join(" ")
        );
    }
    for spec in &dumps {
        let (addr_s, len_s) = spec.split_once(':').unwrap_or((spec.as_str(), "100"));
        let addr = u32::from_str_radix(addr_s.trim_start_matches("0x"), 16).unwrap_or(0);
        let len = u32::from_str_radix(len_s.trim_start_matches("0x"), 16).unwrap_or(256);
        dump_ram(&mut g, addr, len);
    }
    for spec in &dumps_after {
        let (addr_s, len_s) = spec.split_once(':').unwrap_or((spec.as_str(), "100"));
        let addr = u32::from_str_radix(addr_s.trim_start_matches("0x"), 16).unwrap_or(0);
        let len = u32::from_str_radix(len_s.trim_start_matches("0x"), 16).unwrap_or(256);
        dump_ram(&mut g, addr, len);
    }
    if let Some(count) = ta_tail {
        if g.cpu.mem.render_count == 0 {
            println!("no STARTRENDER observed");
        } else {
            print_ta_packet_tail(
                "last STARTRENDER packet snapshot",
                &g.cpu.mem.last_render_packets,
                count,
            );
        }
        for (&base, packets) in &g.cpu.mem.ta_streams {
            print_ta_packet_tail(&format!("live TA stream base=0x{base:08x}"), packets, count);
        }
    }
    print_watch(&g);
    for ev in &g.bios.recent_gdrom {
        println!("  {ev}");
    }
    if let Some(spec) = disasm_spec.as_deref() {
        // With --start-after, disassemble the same post-input guest state that
        // the summary above describes, rather than doing a separate cold run.
        for part in spec.split(',') {
            let (addr_s, len_s) = part.trim().split_once(':').unwrap_or((part.trim(), "64"));
            let addr = u32::from_str_radix(addr_s.trim_start_matches("0x"), 16).unwrap_or(0);
            let len = u32::from_str_radix(len_s.trim_start_matches("0x"), 16).unwrap_or(64);
            disasm(&mut g, addr, len);
        }
    }
    if let Some(audit) = &g.aot_audit {
        println!(
            "=== AOT AUDIT SUMMARY: {} missing entries, {} unemitted op types ===",
            audit.missing_entries.len(),
            audit.unemitted_ops.len()
        );
        let mut ops: Vec<_> = audit.unemitted_ops.values().collect();
        ops.sort_by_key(|h| h.first_step);
        for h in ops {
            println!(
                "  UNEMITTED_OP {:<16} first_step={:<11} first_pc=0x{:08x} raw=0x{:04x} hits={}",
                format!("{:?}", h.op),
                h.first_step,
                h.first_pc,
                h.first_raw,
                h.hits
            );
        }
        let mut entries: Vec<_> = audit.missing_entries.values().collect();
        entries.sort_by_key(|e| e.first_step);
        for e in entries {
            println!(
                "  MISSING_ENTRY 0x{:08x} first_step={:<11} caller=0x{:08x} ({:?}) in_image={} hits={}",
                e.pc, e.first_step, e.caller_pc, e.caller_op, e.in_image, e.hits
            );
        }
    }
    match (frame.as_deref(), &g.frame) {
        (Some(path), Some(f)) => match png::save(path, f.width, f.height, &f.pixels) {
            Ok(()) => println!("frame salvato in {path} ({}x{})", f.width, f.height),
            Err(e) => eprintln!("frame non salvato: {e}"),
        },
        (None, _) => println!("nessun frame richiesto"),
        (Some(_), None) => println!("nessun frame del guest da salvare"),
    }
}

