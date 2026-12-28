use crate::canvas::Canvas;

const BG: u32 = 0x0E12_18;
const PANEL: u32 = 0x16_1C_26;
const WHITE: u32 = 0xE8_EE_F8;
const DIM: u32 = 0x8A_94_A6;
const ACCENT: u32 = 0xFF_C2_1A;
const SELECTED: u32 = 0x24_32_42;

const PAGES: [&str; 4] = ["AUDIO", "GRAPHICS", "CONTROLS", "GENERAL"];

const PAGE_ROWS: [&[&str]; 4] = [
    &[
        "HOST OUTPUT: UNAVAILABLE",
        "HOST AUDIO: NOT IMPLEMENTED",
        "AICA CORE: ACTIVE",
    ],
    &[
        "RENDERER: CPU SOFTWARE",
        "GPU: NOT IMPLEMENTED",
        "WINDOW: PRESERVE ASPECT",
    ],
    &[
        "INPUT: KEYBOARD TO MAPLE",
        "ARROWS: D-PAD",
        "Z / SPACE: A",
        "X / BACKSPACE: B",
        "ENTER: START",
        "A / S: X / Y",
        "W / RSHIFT: ACCELERATE",
        "Q / LSHIFT: BRAKE",
        "KEY REBINDING: N/A",
    ],
    &[
        "GAME EXECUTION PAUSES HERE",
        "MENU KEYS STAY IN MENU",
        "AUDIO / VIDEO / INPUT",
        "ADDED AS SUPPORT LANDS",
    ],
];

pub struct SettingsOverlay {
    open: bool,
    page: usize,
    row: usize,
    previous_keys: [bool; 7],
    settings_path: std::path::PathBuf,
    save_error: bool,
}

impl SettingsOverlay {
    pub fn load(data_dir: &std::path::Path) -> Self {
        let settings_path = data_dir.join("game-settings.toml");
        let page = std::fs::read_to_string(&settings_path)
            .ok()
            .and_then(|text| {
                text.lines().find_map(|line| {
                    let (key, value) = line.split_once('=')?;
                    (key.trim() == "last_page").then(|| value.trim().parse::<usize>().ok()).flatten()
                })
            })
            .filter(|page| *page < PAGES.len())
            .unwrap_or(0);
        Self {
            open: false,
            page,
            row: 0,
            previous_keys: [false; 7],
            settings_path,
            save_error: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Polls F9, Escape, and navigation keys once per host frame.
    pub fn update(&mut self, down: [bool; 7]) -> bool {
        let pressed: [bool; 7] = std::array::from_fn(|index| down[index] && !self.previous_keys[index]);
        self.previous_keys = down;

        if pressed[0] {
            self.open = !self.open;
            return self.open;
        }
        if !self.open {
            return false;
        }
        if pressed[1] {
            self.open = false;
            return false;
        }
        if pressed[2] {
            self.page = (self.page + PAGES.len() - 1) % PAGES.len();
            self.row = 0;
            self.save_page();
        } else if pressed[3] {
            self.page = (self.page + 1) % PAGES.len();
            self.row = 0;
            self.save_page();
        }
        if pressed[4] {
            self.row = (self.row + PAGE_ROWS[self.page].len()) % (PAGE_ROWS[self.page].len() + 1);
        } else if pressed[5] {
            self.row = (self.row + 1) % (PAGE_ROWS[self.page].len() + 1);
        }
        if pressed[6] && self.row == PAGE_ROWS[self.page].len() {
            self.open = false;
        }
        self.open
    }

    fn save_page(&mut self) {
        if let Some(parent) = self.settings_path.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                eprintln!("could not create in-game settings directory: {error}");
                self.save_error = true;
                return;
            }
        }
        let body = format!("# Sega GT in-game settings\nlast_page = {}\n", self.page);
        if let Err(error) = std::fs::write(&self.settings_path, body) {
            eprintln!("could not save in-game settings: {error}");
            self.save_error = true;
        } else {
            self.save_error = false;
        }
    }

    pub fn draw_over(&self, canvas: &Canvas, base: &[u32], base_width: i32, base_height: i32) {
        if !self.open || canvas.width <= 0 || canvas.height <= 0 {
            return;
        }
        let dimmed: Vec<u32> = base
            .iter()
            .map(|pixel| {
                let red = ((pixel >> 16) & 0xFF) * 3 / 8;
                let green = ((pixel >> 8) & 0xFF) * 3 / 8;
                let blue = (pixel & 0xFF) * 3 / 8;
                (red << 16) | (green << 8) | blue
            })
            .collect();
        canvas.fill(0, 0, canvas.width, canvas.height, BG);
        canvas.blit(&dimmed, base_width, base_height, 0, 0);

        let scale = (canvas.width / 640).max(1);
        let margin = 20 * scale;
        let x = margin;
        let y = margin;
        let width = canvas.width - margin * 2;
        let height = canvas.height - margin * 2;
        let rail_width = (width * 29 / 100).max(130 * scale);
        canvas.fill(x, y, width, height, PANEL);
        canvas.fill(x, y, width, 6 * scale, ACCENT);

        let pad = 14 * scale;
        let title_y = y + 18 * scale;
        canvas.text_scaled(x + pad, title_y, "SETTINGS", ACCENT, scale * 2);
        canvas.text_scaled(x + width - 190 * scale, title_y + 2 * scale, "F9 / ESC: RESUME", DIM, scale);
        canvas.fill(x + pad, title_y + 15 * scale, width - pad * 2, scale, DIM);

        let rail_x = x + pad;
        let rail_y = title_y + 30 * scale;
        let body_x = x + rail_width + pad * 2;
        let body_width = x + width - pad - body_x;
        for (index, label) in PAGES.iter().enumerate() {
            let item_y = rail_y + index as i32 * 34 * scale;
            if index == self.page {
                canvas.fill(rail_x, item_y - 4 * scale, rail_width - pad, 27 * scale, SELECTED);
                canvas.fill(rail_x, item_y - 4 * scale, 4 * scale, 27 * scale, ACCENT);
            }
            canvas.text_scaled(rail_x + 12 * scale, item_y, label, if index == self.page { WHITE } else { DIM }, scale);
        }

        canvas.fill(x + rail_width, rail_y - 4 * scale, scale, height - 60 * scale, DIM);
        canvas.text_scaled(body_x, rail_y, PAGES[self.page], WHITE, scale * 2);
        canvas.text_scaled(body_x, rail_y + 19 * scale, "CURRENT SUPPORT STATUS", DIM, scale);
        let rows_y = rail_y + 48 * scale;
        let row_height = ((height - 160 * scale) / (PAGE_ROWS[self.page].len() as i32 + 2))
            .clamp(8 * scale, 22 * scale);
        for (index, label) in PAGE_ROWS[self.page].iter().enumerate() {
            let item_y = rows_y + index as i32 * row_height;
            if index == self.row {
                canvas.fill(body_x - 6 * scale, item_y - 3 * scale, body_width, row_height, SELECTED);
            }
            canvas.text_scaled(body_x, item_y, label, if index == self.row { WHITE } else { DIM }, scale);
        }
        let resume_row = PAGE_ROWS[self.page].len();
        let resume_y = rows_y + resume_row as i32 * row_height + 8 * scale;
        if self.row == resume_row {
            canvas.fill(body_x - 6 * scale, resume_y - 3 * scale, body_width, row_height, SELECTED);
        }
        canvas.text_scaled(body_x, resume_y, "RESUME GAME  [ENTER]", if self.row == resume_row { ACCENT } else { WHITE }, scale);

        let footer = if self.save_error {
            "SETTINGS SAVE FAILED"
        } else {
            "LEFT / RIGHT: SECTION    UP / DOWN: ITEM"
        };
        canvas.text_scaled(
            x + pad,
            y + height - 19 * scale,
            footer,
            if self.save_error { ACCENT } else { DIM },
            scale,
        );
    }
}
