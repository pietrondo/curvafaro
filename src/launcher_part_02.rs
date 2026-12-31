#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_active_setup_stage_is_indeterminate() {
        let stages = [
            SetupStage::Verify,
            SetupStage::Stage,
            SetupStage::Translate,
            SetupStage::Compile,
            SetupStage::Finalize,
        ];
        for (i, stage) in stages.into_iter().enumerate() {
            for lang in [Language::English, Language::Italian] {
                assert!(stage
                    .line(lang, None)
                    .starts_with(&format!("progress 0 {}/5 ", i + 1)));
            }
        }
    }

    #[test]
    fn cargo_reports_only_elapsed_time_not_percent_or_remaining_time() {
        assert_eq!(
            SetupStage::Compile.line(Language::English, Some(Duration::from_secs(125))),
            "progress 0 4/5 Build with Rust in progress (elapsed: 2:05)"
        );
        assert_eq!(
            SetupStage::Compile.line(Language::Italian, Some(Duration::from_secs(7))),
            "progress 0 4/5 Compilazione con Rust in corso (trascorsi: 0:07)"
        );
    }

    #[test]
    fn setup_reports_done_only_at_verified_success_or_cache_hit() {
        assert_eq!(
            SetupStage::AlreadyBuilt.line(Language::Italian, None),
            "progress 1 Already built"
        );
        assert_eq!(
            SetupStage::Ready.line(Language::English, None),
            "progress 1 Ready"
        );
        assert_eq!(
            SetupStage::Ready.line(Language::Italian, None),
            "progress 1 Pronto"
        );
    }

    #[test]
    fn locale_uses_italian_when_requested_and_falls_back_to_english() {
        for value in ["it", "it_IT.UTF-8", "IT-it"] {
            assert_eq!(Language::from_locale(value).text("en", "it"), "it");
        }
        for value in ["", "C", "en_US.UTF-8", "itinerary"] {
            assert_eq!(Language::from_locale(value).text("en", "it"), "en");
        }
    }

    #[test]
    fn sdk_accepts_no_unverified_or_alternate_disc() {
        assert!(check_copy("missing.nrg")
            .err()
            .unwrap()
            .starts_with("wrong-input game "));
        assert!(check_copy("dummy.chd")
            .err()
            .unwrap()
            .contains("not supported"));
    }

    #[test]
    fn bundle_contains_rust_sources_but_no_translated_game() {
        let files = source_files().collect::<Vec<_>>();
        assert!(files.contains(&"src/main.rs"));
        assert!(files.contains(&"src/gen.rs"));
        assert!(files.contains(&"functions.extra"));
        assert!(!files.iter().any(|name| name.starts_with("src/gen/")));
    }

    #[test]
    fn translation_identity_changes_when_main_seed_logic_changes() {
        let program = crate::verify::Program {
            data: Vec::new(),
            sha256: "disc-hash".to_owned(),
            layout_sha256: "layout-hash".to_owned(),
            revision: "test".to_owned(),
        };
        let sources = vec![
            ("functions.extra", b"seeds".to_vec()),
            ("src/main.rs", b"fn seeds_v1() {}".to_vec()),
        ];
        let first = translation_identity(&program, &sources);
        let changed = vec![
            ("functions.extra", b"seeds".to_vec()),
            ("src/main.rs", b"fn seeds_v2() {}".to_vec()),
        ];
        assert_ne!(first, translation_identity(&program, &changed));
    }

    #[cfg(windows)]
    #[test]
    fn windows_build_root_drops_verbatim_prefix_for_mingw_ld() {
        let path = PathBuf::from(
            r"\\?\C:\Users\Alice\AppData\Roaming\curvafaro\cache\native-build",
        );
        assert_eq!(
            strip_verbatim_prefix(path),
            PathBuf::from(r"C:\Users\Alice\AppData\Roaming\curvafaro\cache\native-build")
        );
        let unc = PathBuf::from(r"\\?\UNC\server\share\curvafaro");
        assert_eq!(strip_verbatim_prefix(unc), PathBuf::from(r"\\server\share\curvafaro"));
    }

    #[test]
    fn binary_name_matches_target_platform() {
        let path = binary(Path::new("native-build"));
        let expected = if cfg!(windows) { "segagt.exe" } else { "segagt" };
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some(expected));
    }

    #[test]
    fn split_workspace_manifest_wires_core_and_parallel_part_crates() {
        let toml = build_workspace_manifest(4);
        assert!(toml.contains("\"core\""));
        assert!(toml.contains("\"gen_crates/part_000\""));
        assert!(toml.contains("\"gen_crates/part_003\""));
        assert!(toml.contains("default = [\"split-gen\"]"));
        assert!(toml.contains("segagt-core = { path = \"core\" }"));
        assert!(is_core_source("src/dc/cpu.rs"));
        assert!(is_core_source("src/sh4/emit.rs"));
        assert!(!is_core_source("src/gpu/d3d11.rs"));
        assert!(!is_core_source("src/settings.rs"));
    }
}
