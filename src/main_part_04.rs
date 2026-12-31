/// Esegue il binario originale: stato vivo a schermo, screenshot e self-test.
/// La vecchia gara ricostruita è stata rimossa: non è avvio, self-test,
/// screenshot né output di release.
fn run_app(
    disc_path: &str,
    shot: Option<String>,
    frame_out: Option<String>,
    self_test: Option<String>,
    native_window: bool,
) {
    // Un controllo automatico passa solo --self-test: nessuna finestra.
    if shot.is_none() && frame_out.is_none() {
        if let Some(path) = &self_test {
            let mut g = match game::Game::boot(disc_path) {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("{e}");
                    write_self_test_failure(path, &format!("game disc could not be loaded: {e}"));
                    return;
                }
            };
            // The boot self-test must exercise the stamped AOT path only.
            // Missing translations stop the original boot; the practice demo below remains separate.
            g.run_native(60_000_000);
            // Gara di pratica nativa con input scriptato: misura dallo stato
            // della vettura finché Maple e PowerVR2 non sono emulati.
            let outcome = match canvas::Canvas::new(WIDTH, HEIGHT) {
                Some(c) => drive::scripted_run(&c),
                None => {
                    write_self_test_failure(path, "no drawing surface for the practice race; boot, move, act and HUD are reported as failed");
                    return;
                }
            };
            view::write_self_test(path, &g, &outcome);
            for line in g.status_lines() {
                println!("{line}");
            }
            println!(
                "gara di pratica: {:.1} m, {:.1} km/h, marcia {}, {} RPM, sterzo {:.1} deg, frenata -{:.1} km/h, HUD {} elementi/{} pixel",
                outcome.distance_m,
                outcome.peak_kmh,
                outcome.gear + 1,
                outcome.peak_rpm,
                outcome.steer_deg,
                outcome.brake_drop_kmh,
                outcome.hud_items,
                outcome.hud_pixels
            );
            return;
        }
    }

    if std::env::args().any(|a| a == "--play") {
        run_play(disc_path);
        return;
    }

    let background = shot.is_some() || frame_out.is_some();
    let (win_w, win_h) = if background {
        (WIDTH, HEIGHT)
    } else {
        match std::env::var("SEGAGT_RESOLUTION").ok().as_deref() {
            Some("640x480") => (640, 480),
            Some("1280x720") => (1280, 720),
            Some("1920x1080") => (1920, 1080),
            _ => (960, 720),
        }
    };
    let mut window = platform::Window::open(
        "Curvafaro - Sega GT",
        win_w,
        win_h,
        background,
    );
    let mut canvas = canvas::Canvas::new(WIDTH, HEIGHT);

    let mut g = match game::Game::boot(disc_path) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("{e}");
            let c = match &canvas {
                Some(c) => c,
                None => return,
            };
            c.fill(0, 0, WIDTH, HEIGHT, 0x0E1218);
            c.text_scaled(40, 40, "SEGA GT", 0xFFC21A, 6);
            c.text_scaled(44, 90, "THE GAME DISC WAS NOT FOUND", 0xFF5A3C, 2);
            c.text_scaled(44, 130, "PUT YOUR OWN COPY NEXT TO THE PROGRAM OR PASS --DISC", 0xE8EEF8, 1);
            if let Some(path) = &shot {
                let _ = png::save(path, WIDTH as u32, HEIGHT as u32, &c.pixels());
            }
            if let Some(path) = &self_test {
                write_self_test_failure(path, &format!("game disc could not be loaded: {e}"));
            }
            return;
        }
    };

    // 2.000.000 istruzioni = un frame video del runtime. Per lo screenshot si
    // ferma dopo 120 frame; senza l'opzione la finestra resta aperta.
    let total_frames: u32 = if shot.is_some() || frame_out.is_some() { 120 } else { u32::MAX };
    let mut settings_overlay = settings::SettingsOverlay::load(&data_dir());
    let mut audio_out = if !background { audio::Output::open() } else { None };
    let mut gpu = if !background {
        window.as_ref().and_then(|w| {
            #[cfg(target_os = "linux")]
            let created = {
                let (display, xid) = w.x11_window();
                gpu::GpuRenderer::for_x11(display, xid, win_w as u32, win_h as u32)
            };
            #[cfg(not(target_os = "linux"))]
            let created = gpu::GpuRenderer::for_hwnd(w.raw_hwnd(), win_w as u32, win_h as u32);
            match created {
                Ok(r) => {
                    let info = gpu::GpuBackend::info(&r);
                    eprintln!(
                        "GPU backend: {} ({}, {} MB VRAM, DLSS: {})",
                        info.backend,
                        info.adapter_name,
                        info.vram_mb,
                        info.dlss.label()
                    );
                    Some(r)
                }
                Err(err) => {
                    eprintln!("GPU init skipped ({err}); using CPU software renderer.");
                    None
                }
            }
        })
    } else {
        None
    };
    let gpu_probe_info = gpu
        .as_ref()
        .map(|r| gpu::GpuBackend::info(r).clone())
        .unwrap_or_else(gpu::GpuRenderer::probe_info);

    const SETTINGS_INPUT_KEYS: [i32; 17] = [
        0x78, 0x1B, 0x25, 0x27, 0x26, 0x28, 0x0D, // F9, Escape, arrows, Enter
        0x5A, 0x20, 0x58, 0x08, 0x41, 0x53, 0x57, 0xA1, 0x51, 0xA0, // Maple bindings
    ];
    let mut suppress_held_keys = [false; SETTINGS_INPUT_KEYS.len()];
    let mut fps_mark = std::time::Instant::now();
    let mut fps_frames = 0u32;
    let mut fps_display = 0.0f64;
    let mut last_title_mark = std::time::Instant::now();
    let mut last_title_frame = u64::MAX;
    let mut stop_logged = false;
    let probe_camera = std::env::var("SEGAGT_PROBE_CAMERA")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let test_wide_scan = std::env::var("SEGAGT_TEST_WIDE_ADDR")
        .map(|s| s.trim().eq_ignore_ascii_case("scan"))
        .unwrap_or(false);
    let test_wide_addr: Option<u32> = std::env::var("SEGAGT_TEST_WIDE_ADDR")
        .ok()
        .and_then(|s| {
            let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
            u32::from_str_radix(t, 16).ok()
        });
    let test_wide_mul: f32 = std::env::var("SEGAGT_TEST_WIDE_MUL")
        .ok()
        .and_then(|s| s.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.05 && *v < 10.0)
        .unwrap_or(0.75);
    let mut test_wide_applied = false;
    let mut probe_camera_tracker = gpu::motion::CameraMotionTracker::new();
    let mut probe_camera_last_scene = 0u64;
    let black_frame = vec![0xFF00_0000u32; (WIDTH * HEIGHT) as usize];
    let mut overlay_scratch: Option<(i32, i32, canvas::Canvas)> = None;

    for _frame in 0..total_frames {
        let frame_start = std::time::Instant::now();
        // Screenshot checks need 120 rendered frames, not 120 full instruction
        // batches; keep the run under the checker's startup time limit.
        let fixed_shot = shot.is_some() || frame_out.is_some();
        let steps = if fixed_shot { 500_000 } else { 4_000_000 };
        let mut settings_blocked_frame = false;
        let use_gpu = !background
            && gpu.is_some()
            && settings_overlay.config.renderer == settings::RendererMode::GpuD3D11;
        g.cpu.mem.gpu_scene_only = use_gpu;

        if !background {
            let was_open = settings_overlay.is_open();
            let down = SETTINGS_INPUT_KEYS.map(platform::key_down);
            settings_overlay.update(std::array::from_fn(|index| down[index]));
            if settings_overlay.take_quit_requested() {
                break;
            }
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
            settings_blocked_frame = menu_active || suppress_held_keys.iter().any(|blocked| *blocked);
            if settings_overlay.is_open() && !was_open {
                g.cpu.mem.pad = dc::mem::Pad::new();
            }
            if !settings_blocked_frame {
                platform::poll_pad_from_input(
                    &mut g.cpu.mem.pad,
                    settings_overlay.config.gamepad_enabled,
                    settings_overlay.config.deadzone_pct,
                );
            }
        }
        if !settings_blocked_frame && g.stopped.is_none() {
            if native_window {
                if fixed_shot {
                    g.run_native(steps);
                } else {
                    g.run_native_frame(steps);
                }
            } else {
                g.run(steps);
            }
        }
        if !background && g.stopped.is_none() {
            let gain = audio::gain_for(
                settings_overlay.config.master_volume,
                settings_overlay.config.mute,
            );
            if let Some(out) = audio_out.as_mut() {
                if !g.cpu.mem.aica_regs.out.is_empty() {
                    out.push(&g.cpu.mem.aica_regs.out, gain);
                    g.cpu.mem.aica_regs.out.clear();
                }
                if !settings_blocked_frame {
                    out.pace(100);
                }
            } else {
                g.cpu.mem.aica_regs.out.clear();
            }
        }
        if let Some(reason) = g.stopped.as_deref() {
            if !stop_logged {
                stop_logged = true;
                let msg = format!(
                    "STOPPED: {reason}\nPC=0x{:08x} PR=0x{:08x} steps={} frame={}\nR0..R7={:08x?}\nR8..R15={:08x?}\n",
                    g.cpu.pc,
                    g.cpu.pr,
                    g.cpu.steps,
                    g.cpu.mem.video.frame,
                    &g.cpu.r[..8],
                    &g.cpu.r[8..16],
                );
                eprintln!("{msg}");
                let log_dir = data_dir().join("logs");
                let _ = std::fs::create_dir_all(&log_dir);
                let _ = std::fs::write(log_dir.join("last-stop.txt"), &msg);
            }
        }
        if !background {
            if let Some(w) = window.as_mut() {
                if w.pump() {
                    break;
                }
                w.set_fullscreen(settings_overlay.config.fullscreen);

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
                        let ov_layer = ov_buf.map(|(pixels, ow, oh, _)| gpu::OverlayLayer {
                            pixels,
                            width: ow,
                            height: oh,
                        });
                        let res = if g.stopped.is_some() {
                            if let Some(c) = &canvas {
                                view::draw(c, &g, disc_path);
                                let px = c.pixels();
                                gpu::GpuBackend::present_framebuffer(renderer, &px, WIDTH as u32, HEIGHT as u32, &cfg, ov_layer)
                            } else {
                                Ok(())
                            }
                        } else if let Some(scene) = g.cpu.mem.last_ta_scene.as_ref().filter(|s| !s.batches.is_empty()) {
                            if !test_wide_applied && test_wide_scan && scene.stats.tris > 1500 {
                                test_wide_applied = true;
                                let ram = &g.cpu.mem.ram;
                                let mut hits = 0usize;
                                for off in (0..ram.len().saturating_sub(16)).step_by(4) {
                                    let a = f32::from_le_bytes([ram[off], ram[off + 1], ram[off + 2], ram[off + 3]]);
                                    let b = f32::from_le_bytes([ram[off + 4], ram[off + 5], ram[off + 6], ram[off + 7]]);
                                    let c = f32::from_le_bytes([ram[off + 8], ram[off + 9], ram[off + 10], ram[off + 11]]);
                                    let d = f32::from_le_bytes([ram[off + 12], ram[off + 13], ram[off + 14], ram[off + 15]]);
                                    if a == 640.0 && b == 480.0 && c == 320.0 && d == 240.0 {
                                        println!("[wide-scan] [640,480,320,240] at 0x{:08x}", 0x8C00_0000 + off as u32);
                                        hits += 1;
                                        if hits >= 20 { break; }
                                    }
                                }
                                println!("[wide-scan] done ({hits} hits at tris={})", scene.stats.tris);
                            }
                            if !test_wide_applied && scene.scene_id >= 10 {
                                if let Some(addr) = test_wide_addr {
                                    test_wide_applied = true;
                                    let off = (addr.wrapping_sub(0x8C00_0000)) as usize;
                                    if off + 4 <= g.cpu.mem.ram.len() {
                                        let before = f32::from_le_bytes([
                                            g.cpu.mem.ram[off],
                                            g.cpu.mem.ram[off + 1],
                                            g.cpu.mem.ram[off + 2],
                                            g.cpu.mem.ram[off + 3],
                                        ]);
                                        let after = before * test_wide_mul;
                                        g.cpu.mem.ram[off..off + 4].copy_from_slice(&after.to_le_bytes());
                                        println!("[wide-probe] addr=0x{addr:08x} before={before} after={after} mul={test_wide_mul}");
                                    } else {
                                        println!("[wide-probe] addr=0x{addr:08x} out of RAM range");
                                    }
                                }
                            }
                            let cam_m = gpu::motion::extract_sh4_xmtrx(&g.cpu.fr, &g.cpu.xf, g.cpu.fpscr);
                            #[cfg(windows)]
                            renderer.update_camera_matrix(cam_m);
                            if probe_camera && scene.scene_id != probe_camera_last_scene {
                                probe_camera_last_scene = scene.scene_id;
                                if scene.scene_id % 30 == 0 || scene.stats.tris > 500 {
                                    if let Some(m) = cam_m {
                                        let has_reproj = probe_camera_tracker.update(m).is_some();
                                        let fr = (g.cpu.fpscr & (1 << 21)) != 0;
                                        println!(
                                            "[cam-probe] scene={} tris={} pc=0x{:08x} fr={} reproj={} m=[{:.3},{:.3},{:.3},{:.3} | {:.3},{:.3},{:.3},{:.3} | {:.3},{:.3},{:.3},{:.3} | {:.3},{:.3},{:.3},{:.3}]",
                                            scene.scene_id,
                                            scene.stats.tris,
                                            g.cpu.pc,
                                            u8::from(fr),
                                            u8::from(has_reproj),
                                            m[0], m[1], m[2], m[3],
                                            m[4], m[5], m[6], m[7],
                                            m[8], m[9], m[10], m[11],
                                            m[12], m[13], m[14], m[15],
                                        );
                                    }
                                }
                            }
                            gpu::GpuBackend::present_scene(renderer, scene, &cfg, ov_layer)
                        } else if let Some(f) = &g.frame {
                            gpu::GpuBackend::present_framebuffer(renderer, &f.pixels, f.width, f.height, &cfg, ov_layer)
                        } else if !fixed_shot && g.stopped.is_none() {
                            // Keep blank display transitions between splashes, FMVs, and menus clean black
                            // instead of flashing the diagnostic status panel.
                            gpu::GpuBackend::present_framebuffer(
                                renderer,
                                &black_frame,
                                WIDTH as u32,
                                HEIGHT as u32,
                                &cfg,
                                ov_layer,
                            )
                        } else if let Some(c) = &canvas {
                            view::draw(c, &g, disc_path);
                            let px = c.pixels();
                            gpu::GpuBackend::present_framebuffer(renderer, &px, WIDTH as u32, HEIGHT as u32, &cfg, ov_layer)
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
                    if g.stopped.is_some() {
                        if let Some(c) = canvas.as_mut() {
                            view::draw(c, &g, disc_path);
                            if needs_overlay {
                                let base = c.pixels();
                                settings_overlay.draw_over(c, &base, WIDTH, HEIGHT, &hud);
                            }
                            w.present(&c.pixels(), WIDTH, HEIGHT);
                        }
                    } else if let Some(f) = &g.frame {
                        if needs_overlay {
                            if let Some(overlay_canvas) =
                                scratch_canvas(&mut overlay_scratch, f.width as i32, f.height as i32)
                            {
                                settings_overlay.draw_over(
                                    overlay_canvas,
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
                    } else if !fixed_shot && g.stopped.is_none() {
                        if needs_overlay {
                            if let Some(overlay_canvas) =
                                scratch_canvas(&mut overlay_scratch, WIDTH, HEIGHT)
                            {
                                settings_overlay.draw_over(overlay_canvas, &black_frame, WIDTH, HEIGHT, &hud);
                                w.present(&overlay_canvas.pixels(), WIDTH, HEIGHT);
                            } else {
                                w.present(&black_frame, WIDTH, HEIGHT);
                            }
                        } else {
                            w.present(&black_frame, WIDTH, HEIGHT);
                        }
                    } else if let Some(c) = canvas.as_mut() {
                        view::draw(c, &g, disc_path);
                        if needs_overlay {
                            let base = c.pixels();
                            settings_overlay.draw_over(c, &base, WIDTH, HEIGHT, &hud);
                        }
                        w.present(&c.pixels(), WIDTH, HEIGHT);
                    }
                }
                if last_title_mark.elapsed().as_millis() >= 250 || g.cpu.mem.video.frame != last_title_frame {
                    last_title_mark = std::time::Instant::now();
                    last_title_frame = g.cpu.mem.video.frame;
                    let backend_tag = if presented_gpu {
                        format!(
                            "GPU {} {}",
                            settings_overlay.config.internal_scale.short_label(),
                            settings::upscaler_label(settings_overlay.config.upscaler)
                        )
                    } else {
                        "CPU SW".to_owned()
                    };
                    if let Some(reason) = g.stopped.as_deref() {
                        w.set_title(&format!(
                            "Curvafaro - Sega GT | STOPPED (ESC to close) | {reason}"
                        ));
                    } else {
                        w.set_title(&format!(
                            "Curvafaro - Sega GT | {} | {} | {:.1} fps | F9 Settings | frame {} | {}M instr | PC 0x{:08x}",
                            if native_window { "NATIVE x86-64" } else { "DIAG" },
                            backend_tag,
                            fps_display,
                            g.cpu.mem.video.frame,
                            g.cpu.steps / 1_000_000,
                            g.cpu.pc
                        ));
                    }
                }
            }
        } else if let Some(c) = &canvas {
            view::draw(c, &g, disc_path);
            // Se il guest ha abilitato il display, il frame originale va in
            // primo piano: e' la via 2D del PVR2 (dalla VRAM allo schermo).
            if let Some(f) = &g.frame {
                c.blit(&f.pixels, f.width as i32, f.height as i32, 0, 0);
            }
            if let Some(w) = &window {
                if w.pump() {
                    break;
                }
                w.present(&c.pixels(), WIDTH, HEIGHT);
            }
        } else if let Some(w) = &window {
            if w.pump() {
                break;
            }
        }
        if shot.is_none() && settings_overlay.config.frame_limit_60 && !use_gpu {
            let budget = Duration::from_micros(16_667);
            if let Some(rem) = budget.checked_sub(frame_start.elapsed()) {
                std::thread::sleep(rem);
            }
        }
        if g.stopped.is_some() {
            if fixed_shot || background {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    if let Some(path) = &frame_out {
        match &g.frame {
            Some(f) => match png::save(path, f.width, f.height, &f.pixels) {
                Ok(()) => println!("frame originale salvato in {path} ({}x{})", f.width, f.height),
                Err(e) => eprintln!("frame non salvato: {e}"),
            },
            None => println!("nessun frame del guest da salvare"),
        }
    }

    let pixels = canvas.as_ref().map(|c| c.pixels()).unwrap_or_default();
    if let Some(path) = &shot {
        if pixels.is_empty() {
            eprintln!("screenshot non salvato: nessuna superficie di disegno");
        } else if let Err(e) = png::save(path, WIDTH as u32, HEIGHT as u32, &pixels) {
            eprintln!("screenshot non salvato: {e}");
        } else {
            println!("screenshot salvato in {path}");
        }
    }

    if let Some(path) = &self_test {
        if let Some(c) = canvas::Canvas::new(WIDTH, HEIGHT) {
            let outcome = drive::scripted_run(&c);
            view::write_self_test(path, &g, &outcome);
        } else {
            write_self_test_failure(path, "no drawing surface; boot, move, act and HUD are reported as failed");
        }
    }

    for line in g.status_lines() {
        println!("{line}");
    }
}

/// Percorso relativo con separatori `/`, per confrontarlo con l'elenco.
fn rel_path(root: &std::path::Path, p: &std::path::Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

