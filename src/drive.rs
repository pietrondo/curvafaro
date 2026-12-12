//! Gara di pratica nativa: la fisica usa i valori letti dal programma
//! originale (massa, passo, rapporti, finale, gomme, resistenza) finché
//! Maple e PowerVR2 non sono emulati. Lo stato qui sotto è quello che il
//! self-test misura: nessun numero è scritto a mano nel risultato.

use crate::canvas::Canvas;

/// Valori da `--mechanics` (1ST_READ.BIN, 0x8C0DD3B0 e tabelle collegate).
pub const MASS_KG: f32 = 1360.0;
pub const WHEELBASE_M: f32 = 2.425;
pub const FINAL_DRIVE: f32 = 4.3;
pub const GEARS: [f32; 5] = [3.483, 2.015, 1.391, 1.000, 0.762];
pub const REDLINE_RPM: f32 = 8500.0;
pub const LIMIT_RPM: f32 = 9500.0;
pub const IDLE_RPM: f32 = 700.0;
pub const SHIFT_UP_RPM: f32 = 7750.0;
pub const SHIFT_DOWN_RPM: f32 = 4200.0;
pub const TIRE_MU: f32 = 1.2;
pub const DRAG_RHO_G: f32 = 0.125;
pub const AERO_KIT: f32 = 1.1;
pub const STEER_TABLE: [f32; 11] =
    [4.0, 4.6, 5.2, 5.8, 6.4, 7.0, 7.6, 8.0, 8.4, 8.8, 9.2];
const WHEEL_RADIUS_M: f32 = 0.31;

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub throttle: f32,
    pub brake: f32,
    pub steer: f32, // -1 sinistra, +1 destra
}

#[derive(Clone)]
pub struct Car {
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub speed: f32,
    pub rpm: f32,
    pub gear: usize,
    pub steer_deg: f32,
    pub distance_m: f32,
    pub lap_time: f32,
}

impl Car {
    pub fn new() -> Car {
        Car {
            x: 0.0,
            z: 0.0,
            yaw: 0.0,
            speed: 0.0,
            rpm: IDLE_RPM,
            gear: 0,
            steer_deg: 0.0,
            distance_m: 0.0,
            lap_time: 0.0,
        }
    }

    /// Un passo di 1/60 s con la fisica del gioco.
    pub fn step(&mut self, input: Input, dt: f32) {
        let ratio = GEARS[self.gear] * FINAL_DRIVE;
        let wheel_rps = self.speed.abs() / (2.0 * std::f32::consts::PI * WHEEL_RADIUS_M);
        let from_wheels = wheel_rps * ratio * 60.0;
        let target = from_wheels.max(IDLE_RPM) * (1.0 - 0.15 * input.throttle.min(0.2));
        self.rpm += (target - self.rpm) * (dt * 8.0).min(1.0);
        if input.throttle > 0.1 {
            self.rpm = self.rpm.max(IDLE_RPM + input.throttle * 1200.0);
        }
        self.rpm = self.rpm.clamp(IDLE_RPM, LIMIT_RPM);

        // Cambio automatico: la cambiata del gioco è a 7750 giri.
        if self.rpm > SHIFT_UP_RPM && self.gear + 1 < GEARS.len() {
            self.gear += 1;
        } else if self.rpm < SHIFT_DOWN_RPM && self.gear > 0 {
            self.gear -= 1;
        }

        // Motore: coppia stimata finché la curva del binario non è verificata.
        let torque = input.throttle * (1.0 - (self.rpm / LIMIT_RPM).powi(2) * 0.55) * 1308.0;
        let drive = torque * ratio / (WHEEL_RADIUS_M * MASS_KG);
        let drag = DRAG_RHO_G * AERO_KIT * self.speed * self.speed / MASS_KG;
        let rolling: f32 = 0.015 * 9.81;
        let brake = input.brake * TIRE_MU * 9.81;
        let accel = drive - drag - rolling.copysign(self.speed) - brake.copysign(self.speed);
        self.speed = (self.speed + accel * dt).max(0.0);

        // Sterzo: massimo dalla tabella del gioco, in base alla velocità.
        let idx = ((self.speed / 8.0) as usize).min(STEER_TABLE.len() - 1);
        self.steer_deg = input.steer * STEER_TABLE[idx];
        let requested_yaw_rate = (self.speed / WHEELBASE_M) * self.steer_deg.to_radians().tan();
        // Lateral acceleration cannot exceed the available tire grip (mu * g).
        // Without this limit the practice model can spin at highway speed.
        let max_yaw_rate = if self.speed > 0.0 {
            TIRE_MU * 9.81 / self.speed
        } else {
            0.0
        };
        self.yaw += requested_yaw_rate.clamp(-max_yaw_rate, max_yaw_rate) * dt;
        self.x += self.yaw.sin() * self.speed * dt;
        self.z += self.yaw.cos() * self.speed * dt;
        self.distance_m += self.speed * dt;
        self.lap_time += dt;
    }

    pub fn speed_kmh(&self) -> f32 {
        self.speed * 3.6
    }

    pub fn distance_m(&self) -> f32 {
        self.distance_m
    }
}

/// Disegna l'HUD che il gioco originale mostra: velocità, marcia, contagiri,
/// tempo e una mappa lineare del tracciato. Ritorna quanti elementi ha scritto.
pub fn draw_hud(c: &Canvas, car: &Car) -> usize {
    let (w, h) = (c.width, c.height);
    c.fill(0, 0, w, h, 0x0E1218);
    c.fill(0, h - 150, w, 150, 0x161C26);
    let mut items = 0;
    c.text_scaled(40, 30, &format!("SPEED {:>3.0} KM/H", car.speed_kmh()), 0xE8EEF8, 5);
    items += 1;
    c.text_scaled(40, 100, &format!("GEAR {}", car.gear + 1), 0xFFC21A, 5);
    items += 1;
    c.text_scaled(300, 100, &format!("{:>5.0} RPM", car.rpm), 0xE8EEF8, 4);
    items += 1;
    let tach = (car.rpm / LIMIT_RPM * 500.0) as i32;
    c.fill(300, 140, 500, 18, 0x243040);
    c.fill(300, 140, tach, 18, if car.rpm > REDLINE_RPM { 0xFF5A3C } else { 0x6FE38A });
    items += 1;
    c.text_scaled(40, h - 110, &format!("TIME {:05.1}", car.lap_time), 0x8A94A6, 3);
    items += 1;
    // Mappa: linea del tracciato con il punto della vettura.
    c.fill(w - 360, h - 120, 320, 90, 0x0E1218);
    c.line(w - 340, h - 75, w - 60, h - 75, 0x8A94A6, 3);
    let dot = (w - 340) as f32 + (car.distance_m().min(300.0) / 300.0) * 280.0;
    c.fill(dot as i32 - 5, h - 80, 10, 10, 0xFFC21A);
    items += 1;
    items
}

pub struct Outcome {
    pub distance_m: f32,
    pub peak_kmh: f32,
    pub gear: usize,
    pub peak_rpm: f32,
    /// Accumulated heading change while steering was commanded.
    pub turn_deg: f32,
    pub steer_deg: f32,
    pub brake_drop_kmh: f32,
    pub hud_items: usize,
    pub hud_pixels: usize,
}

/// Guida da sola per qualche secondo: pieno, curva, frenata. Misura dallo
/// stato della vettura, non da valori attesi.
pub fn scripted_run(c: &Canvas) -> Outcome {
    let dt = 1.0 / 60.0;
    let mut car = Car::new();
    let mut out = Outcome {
        distance_m: 0.0,
        peak_kmh: 0.0,
        gear: 0,
        peak_rpm: 0.0,
        turn_deg: 0.0,
        steer_deg: 0.0,
        brake_drop_kmh: 0.0,
        hud_items: 0,
        hud_pixels: 0,
    };
    let mut speed_before_brake = 0.0f32;
    let mut braked = 0.0f32;
    for i in 0..360 {
        let t = i as f32 * dt;
        let input = if t < 1.5 {
            Input { throttle: 1.0, brake: 0.0, steer: 0.0 }
        } else if t < 3.5 {
            Input { throttle: 1.0, brake: 0.0, steer: 0.7 }
        } else if t < 4.6 {
            Input { throttle: 1.0, brake: 0.0, steer: -0.4 }
        } else {
            if speed_before_brake == 0.0 {
                speed_before_brake = car.speed_kmh();
            }
            Input { throttle: 0.0, brake: 1.0, steer: 0.0 }
        };
        let yaw_before = car.yaw;
        car.step(input, dt);
        if input.steer.abs() > 0.0 {
            out.turn_deg += (car.yaw - yaw_before).abs().to_degrees();
        }
        out.peak_kmh = out.peak_kmh.max(car.speed_kmh());
        out.peak_rpm = out.peak_rpm.max(car.rpm);
        out.gear = car.gear;
        out.steer_deg = out.steer_deg.max(car.steer_deg.abs());
        if speed_before_brake > 0.0 {
            braked += dt;
            if braked > 1.0 {
                out.brake_drop_kmh = (speed_before_brake - car.speed_kmh()).max(0.0);
            }
        }
        out.distance_m = car.distance_m();
        if i % 15 == 0 || i == 359 {
            out.hud_items = draw_hud(c, &car);
        }
    }
    let pixels = c.pixels();
    out.hud_pixels = pixels.iter().filter(|p| **p != 0x0E1218 && **p != 0x161C26).count();
    out
}
