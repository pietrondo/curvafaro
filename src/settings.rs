//! Interactive F9 in-game settings overlay & persistent graphics/audio/controls config (`pietr-uuew.8`).
//!
//! Opens/closes on `F9` (pausing guest execution and clearing Maple input while open),
//! persists settings immediately to `{data}/game-settings.toml`, and renders either
//! onto a semi-transparent ARGB buffer for Direct3D 11 GPU compositing or directly
//! onto the software `Canvas`.

include!("settings_part_01.rs");
include!("settings_part_02.rs");
include!("settings_part_03.rs");
