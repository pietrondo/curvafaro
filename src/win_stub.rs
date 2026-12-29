//! Finestra per i sistemi senza la finestra Win32 (Linux e gli altri Unix).
//!
//! Il runtime e gli strumenti funzionano lo stesso: `--screenshot` salva il
//! PNG dal framebuffer software, `--self-test` scrive il risultato, `--trace`,
//! `--prepare` e `--verify-disc` non hanno bisogno di una finestra. La finestra
//! vera su Linux e' il pezzo che manca: qui non si apre nulla e non si prende
//! il focus.

pub struct Window;

/// Nessuna tastiera su questo sistema: il self-test usa l'input scriptato.
pub fn key_down(_key: i32) -> bool {
    false
}

pub fn poll_pad_from_keyboard(_pad: &mut crate::dc::mem::Pad) {}

pub fn poll_pad_from_input(_pad: &mut crate::dc::mem::Pad, _gamepad_enabled: bool, _deadzone_pct: u8) {}

impl Window {
    pub fn open(_title: &str, _width: i32, _height: i32, _background: bool) -> Option<Window> {
        None
    }

    pub fn raw_hwnd(&self) -> *mut std::ffi::c_void {
        std::ptr::null_mut()
    }

    pub fn set_title(&self, _text: &str) {}

    pub fn set_fullscreen(&mut self, _fullscreen: bool) {}

    /// Nessuna coda di messaggi: la finestra non esiste, non si chiude mai.
    pub fn pump(&self) -> bool {
        false
    }

    pub fn present(&self, _pixels: &[u32], _src_w: i32, _src_h: i32) {}
}
