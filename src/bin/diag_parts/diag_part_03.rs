#[cfg(test)]
mod diag_script_tests {
    use super::{parse_press_spec, parse_snap_spec, ScriptInput};

    #[test]
    fn parse_press_spec_maps_buttons_triggers_and_optional_duration() {
        assert_eq!(
            parse_press_spec("3250000000:down"),
            Some(ScriptInput { at: 3_250_000_000, duration: 15_000_000, buttons: 0x0020, rtrig: 0, ltrig: 0 })
        );
        assert_eq!(
            parse_press_spec("3400000000:a:20000000"),
            Some(ScriptInput { at: 3_400_000_000, duration: 20_000_000, buttons: 0x0004, rtrig: 0, ltrig: 0 })
        );
        assert_eq!(
            parse_press_spec("5000000000:gas:50000000"),
            Some(ScriptInput { at: 5_000_000_000, duration: 50_000_000, buttons: 0, rtrig: 255, ltrig: 0 })
        );
        assert_eq!(parse_press_spec("bad"), None);
        assert_eq!(parse_press_spec("100:unknown"), None);
    }

    #[test]
    fn parse_snap_spec_splits_step_and_path() {
        assert_eq!(
            parse_snap_spec("3500000000:target/s1.png"),
            Some((3_500_000_000, "target/s1.png".to_string()))
        );
        assert_eq!(parse_snap_spec("no_colon"), None);
    }
}
