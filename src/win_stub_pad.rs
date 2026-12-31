    pub fn poll_pad_from_keyboard(pad: &mut crate::dc::mem::Pad) {
        let mut buttons = 0u16;
        if key_down(0x0D) { buttons |= 0x0008; } // Enter = START
        if key_down(0x5A) || key_down(0x20) { buttons |= 0x0004; } // Z / Space = A
        if key_down(0x58) || key_down(0x08) { buttons |= 0x0002; } // X / BackSpace = B
        if key_down(0x41) { buttons |= 0x0400; } // A = X
        if key_down(0x53) { buttons |= 0x0200; } // S = Y
        if key_down(0x26) { buttons |= 0x0010; } // Up
        if key_down(0x28) { buttons |= 0x0020; } // Down
        if key_down(0x25) { buttons |= 0x0040; } // Left
        if key_down(0x27) { buttons |= 0x0080; } // Right
        pad.buttons = buttons;
        pad.joy_x = if key_down(0x25) {
            0x00
        } else if key_down(0x27) {
            0xFF
        } else {
            0x80
        };
        pad.right_trigger = if key_down(0x57) || key_down(0xA1) { 0xFF } else { 0 };
        pad.left_trigger = if key_down(0x51) || key_down(0xA0) { 0xFF } else { 0 };
    }
