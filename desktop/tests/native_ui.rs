use nsh_core::element::{px, Root};
use nsh_core::Size;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;
use snout::config::Manager;
use snout::i18n::Lang;
use snout::types::{Config, DesktopTheme, Schema};
use snout_desktop::controller::Paths;
use snout_desktop::{App, AppProps};
use std::time::Duration;
use tempfile::TempDir;

fn workbench() -> (TempDir, Paths, Headless) {
    workbench_with(|_| {})
}

fn workbench_with(configure: impl FnOnce(&mut Config)) -> (TempDir, Paths, Headless) {
    let root = TempDir::new().expect("temporary root");
    let paths = Paths {
        config: root.path().join("config.json"),
        rime: root.path().join("rime"),
        cache: root.path().join("cache"),
    };
    let mut manager = Manager::with_paths(
        paths.config.clone(),
        paths.rime.clone(),
        paths.cache.clone(),
    )
    .expect("temporary manager");
    manager.config.language = "en".into();
    configure(&mut manager.config);
    manager.save().expect("initial configuration");
    let app_paths = paths.clone();
    let app = Root::new::<App>(move || AppProps {
        config_path: app_paths.config.to_string_lossy().to_string().into(),
        rime_path: app_paths.rime.to_string_lossy().to_string().into(),
        cache_path: app_paths.cache.to_string_lossy().to_string().into(),
    });
    let config = EngineConfig {
        viewport: Size::new(px(1040.0), px(760.0)),
        environment: nsh_engine::Environment {
            os: match std::env::consts::OS {
                "macos" => nsh_core::platform::Os::MacOs,
                "windows" => nsh_core::platform::Os::Windows,
                _ => nsh_core::platform::Os::Linux,
            },
            idiom: nsh_core::platform::Idiom::Desktop,
            ..Default::default()
        },
        ui_sets: vec![nsh_base::registry()],
        ..EngineConfig::new(app)
    };
    let mut app = Headless::start(config).expect("real NSH Rust root");
    app.first_render().expect("first native render");
    app.wait_for("Ready")
        .expect("worker loaded temporary configuration");
    (root, paths, app)
}

fn persisted(paths: &Paths) -> Config {
    serde_json::from_slice(&std::fs::read(&paths.config).expect("read configuration"))
        .expect("configuration JSON")
}

#[test]
fn preview_shows_app_update_policy_and_disables_checks() {
    let (_root, _paths, mut app) = workbench();
    navigate(&mut app, "nav-settings", "General");
    app.press("settings-updates").unwrap();
    app.wait_for("Self-update disabled in preview")
        .expect("preview policy is visible");
    assert!(!app.screen().enabled("check-app-update").unwrap());
    assert!(!app.screen().shows("Update & restart"));
}

fn settings_panel(app: &mut Headless, tab: &str, control: &str) {
    navigate(app, "nav-settings", "General");
    app.press(tab).unwrap();
    app.wait_for(control).unwrap();
}

#[test]
fn language_changes_translate_settings_and_revert_across_tabs() {
    let (_root, paths, mut app) =
        workbench_with(|config| config.user_data_policy = "preserve".into());
    navigate(&mut app, "nav-settings", "Language");
    app.wait_for("System").unwrap();
    app.press("language-trigger").unwrap();
    app.wait_for("role:option[简体中文]").unwrap();
    app.press("role:option[简体中文]").unwrap();
    for label in [
        "常规",
        "桌面外观",
        "跟随系统外观",
        "跟随系统",
        "保留",
        "询问",
        "文件与工具",
    ] {
        app.wait_for(label).unwrap();
    }
    app.press("tui-theme-trigger").unwrap();
    app.wait_for("role:option[暗色]").unwrap();
    app.press("role:option[暗色]").unwrap();
    app.wait_for("暗色").unwrap();
    app.press("settings-network").unwrap();
    app.wait_for("使用 CNB 镜像").unwrap();
    app.press("settings-updates").unwrap();
    app.wait_for("预览模式下无法更新程序。").unwrap();
    app.press("settings-general").unwrap();
    app.wait_for("暗色").unwrap();
    app.press("discard-draft").unwrap();
    app.wait_for("System").unwrap();
    app.wait_for("Preserve").unwrap();
    assert_eq!(persisted(&paths).language, "en");
}

fn canvas_color(app: &Headless) -> u32 {
    app.screen()
        .view_style("snout-workbench")
        .unwrap()
        .unwrap()
        .background_color
        .unwrap()
}

fn choose_appearance(app: &mut Headless, label: &str) {
    app.press("desktop-theme-trigger").unwrap();
    let option = format!("role:option[{label}]");
    app.wait_for(&option).unwrap();
    assert!(!app.shows("Omarchy · Follow local theme"));
    app.press(&option).unwrap();
    app.wait_for_gone(&option, Duration::from_secs(2)).unwrap();
}

#[test]
fn desktop_palette_previews_reverts_and_saves_without_changing_terminal_or_rime() {
    let (_root, paths, mut app) = workbench_with(|c| c.tui_theme_mode = "dark".into());
    navigate(&mut app, "nav-settings", "Desktop appearance");
    let system = canvas_color(&app);
    let before = persisted(&paths);
    choose_appearance(&mut app, "Omarchy · Tokyo Night");
    app.wait_for("unsaved-changes").unwrap();
    assert_eq!(canvas_color(&app), 0x1a1b26ff);
    assert_eq!(
        app.screen()
            .view_style("nav-settings")
            .unwrap()
            .unwrap()
            .corner_radii,
        [px(0.0); 4]
    );
    assert_eq!(persisted(&paths), before);
    app.press("discard-draft").unwrap();
    app.wait_for("Follow system").unwrap();
    assert_eq!(canvas_color(&app), system);
    assert_eq!(
        app.screen()
            .view_style("nav-settings")
            .unwrap()
            .unwrap()
            .corner_radii,
        [px(6.0); 4]
    );
    choose_appearance(&mut app, "Omarchy · Flexoki Light");
    app.press("save-draft").unwrap();
    app.wait_for("Completed").unwrap();
    app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
        .unwrap();
    assert_eq!(canvas_color(&app), 0xfffcf0ff);
    assert_eq!(
        persisted(&paths),
        Config {
            desktop_theme: DesktopTheme::FlexokiLight,
            ..before
        }
    );
    assert!(!paths.rime.exists());
    choose_appearance(&mut app, "Follow system");
    app.set_environment("dark system", |e| {
        e.color_scheme = nsh_engine::ColorScheme::Dark
    })
    .unwrap();
    assert_eq!(canvas_color(&app), 0x171b22ff);
    app.set_environment("light system", |e| {
        e.color_scheme = nsh_engine::ColorScheme::Light
    })
    .unwrap();
    assert_eq!(canvas_color(&app), 0xf5f6f8ff);
}

#[test]
fn local_theme_in_an_isolated_profile_falls_back_without_losing_the_preference() {
    let (_root, paths, mut app) = workbench_with(|c| c.desktop_theme = DesktopTheme::Omarchy);
    navigate(&mut app, "nav-settings", "Follow system");
    choose_appearance(&mut app, "Omarchy · Tokyo Night");
    app.press("discard-draft").unwrap();
    app.wait_for("Follow system").unwrap();
    assert_eq!(persisted(&paths).desktop_theme, DesktopTheme::Omarchy);
}

fn wait_for_navigation(app: &mut Headless, navigation: &str, heading: &str) {
    app.wait_until(
        &format!("{navigation} selected and {heading} mounted"),
        Duration::from_secs(5),
        |screen| screen.selected(navigation) == Ok(true) && screen.shows(heading),
    )
    .expect("navigation state and page content committed");
}

fn navigate(app: &mut Headless, navigation: &str, heading: &str) {
    app.press(navigation).expect("sidebar navigation");
    wait_for_navigation(app, navigation, heading);
}

#[test]
fn empty_workbench_distinguishes_missing_versions_and_empty_logs() {
    let (_root, _paths, mut app) = workbench();
    app.wait_for("Not installed").unwrap();
    assert!(app.shows("Not checked"));
    assert!(!app.shows("Latest —"));
    navigate(&mut app, "nav-activity", "Activity");
    app.press("toggle-operation-log").unwrap();
    app.wait_for("No diagnostic entries yet.").unwrap();
    app.press("toggle-operation-log").unwrap();
    app.wait_for_gone("No diagnostic entries yet.", Duration::from_secs(2))
        .unwrap();
}

#[test]
fn actual_root_navigates_all_five_pages_and_lists_every_schema() {
    let (_root, paths, mut app) = workbench();
    assert!(app.shows("Selected scheme"));
    navigate(&mut app, "nav-schemes", "Choose a scheme");
    app.press("wanxiang-edition-trigger").unwrap();
    app.wait_for("role:option[Wanxiang Pro (Flypy)]").unwrap();
    for schema in Schema::all() {
        assert!(
            app.shows(&schema.display_name_lang(Lang::En)),
            "missing schema {schema:?}"
        );
    }
    app.press_key("escape").unwrap();
    for (navigation, expected) in [
        ("nav-appearance", "Candidate window"),
        ("nav-settings", "General"),
        ("nav-activity", "Activity"),
        ("nav-overview", "Selected scheme"),
    ] {
        navigate(&mut app, navigation, expected);
    }
    assert!(
        !paths.rime.exists(),
        "navigation must not install or patch anything"
    );
}

#[test]
fn browsing_scheme_families_restores_the_edition_and_names_the_install_target() {
    let (_root, paths, mut app) = workbench_with(|config| config.schema = Schema::WanxiangMoqi);
    navigate(&mut app, "nav-schemes", "Choose a scheme");
    app.press("wanxiang-edition-trigger").unwrap();
    app.wait_for("role:option[Wanxiang Pro (Flypy)]").unwrap();
    let search = "label:Search Wanxiang edition";
    app.type_text(search, "no-such-edition").unwrap();
    app.wait_for("No matching options").unwrap();
    app.clear(search).unwrap();
    app.type_text(search, "flypy").unwrap();
    app.wait_for("role:option[Wanxiang Pro (Flypy)]").unwrap();
    app.press("role:option[Wanxiang Pro (Flypy)]").unwrap();
    app.wait_for("Selected for installation · Wanxiang Pro (Flypy)")
        .unwrap();
    app.wait_for_gone("role:option[Wanxiang Pro (Flypy)]", Duration::from_secs(2))
        .unwrap();
    app.press("schema-Ice").unwrap();
    app.wait_for_gone("wanxiang-edition-trigger", Duration::from_secs(2))
        .unwrap();
    app.press("schema-WanxiangBase").unwrap();
    app.wait_for("Selected for installation · Wanxiang Pro (Flypy)")
        .unwrap();
    app.press("initialize-scheme").unwrap();
    app.wait_for("Install Wanxiang Pro (Flypy)?").unwrap();
    app.wait_for("confirmation").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("confirmation", Duration::from_secs(2))
        .unwrap();
    app.press("discard-draft").unwrap();
    app.wait_for("Selected for installation · Wanxiang Pro (Moqi)")
        .unwrap();
    assert_eq!(persisted(&paths).schema, Schema::WanxiangMoqi);
    assert!(!paths.rime.exists());
}

#[test]
fn saving_an_unsupported_scheme_keeps_the_model_preference_and_personal_patch() {
    let (_root, paths, mut app) = workbench_with(|config| config.model_patch_enabled = true);
    std::fs::create_dir_all(&paths.rime).unwrap();
    let personal = b"# My settings\npatch:\n  menu/page_size: 6\n";
    navigate(&mut app, "nav-schemes", "Choose a scheme");
    for schema in [Schema::Wubi86Jidian, Schema::Abcm] {
        let patch = paths
            .rime
            .join(format!("{}.custom.yaml", schema.schema_id()));
        std::fs::write(&patch, personal).unwrap();
        app.press(&format!("schema-{schema:?}")).unwrap();
        app.wait_for("Save only").unwrap();
        app.press("save-draft").unwrap();
        app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
            .unwrap();
        assert_eq!(std::fs::read(patch).unwrap(), personal);
        assert_eq!(persisted(&paths).schema, schema);
        assert!(persisted(&paths).model_patch_enabled);
    }
    app.press("schema-Ice").unwrap();
    app.wait_for("Save only").unwrap();
    app.press("save-draft").unwrap();
    app.wait_for("confirmation").unwrap();
}

#[test]
fn draft_actions_follow_navigation_and_revert_without_writing() {
    let (_root, paths, mut app) = workbench();
    app.press("nav-schemes").expect("scheme navigation");
    wait_for_navigation(&mut app, "nav-schemes", "Choose a scheme");
    app.press("schema-Ice").expect("select another scheme");
    app.wait_for("unsaved-changes").expect("draft visible");
    navigate(&mut app, "nav-overview", "Selected scheme");
    assert_eq!(persisted(&paths).schema, Schema::WanxiangBase);
    app.press("discard-draft").expect("revert draft");
    app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
        .expect("draft cleared");
    assert!(app.shows(&Schema::WanxiangBase.display_name_lang(Lang::En)));
    assert_eq!(persisted(&paths).schema, Schema::WanxiangBase);
    assert!(!paths.rime.exists());
}

#[test]
fn keyboard_navigation_save_and_escape_keep_confirmation_safe() {
    let (_root, paths, mut app) = workbench_with(|config| config.model_patch_enabled = true);
    app.press_key("mod+2").expect("scheme shortcut");
    wait_for_navigation(&mut app, "nav-schemes", "Choose a scheme");
    app.press("schema-Ice").expect("change selection");
    app.press_key("mod+s").expect("save shortcut");
    app.wait_for("confirmation").expect("review draft");
    app.press_key("mod+4")
        .expect("navigation during confirmation");
    assert!(app.screen().selected("nav-schemes").expect("selection"));
    app.press_key("escape").expect("dismiss modal");
    app.wait_for_gone("confirmation", Duration::from_secs(2))
        .expect("modal dismissed");
    assert_eq!(persisted(&paths).schema, Schema::WanxiangBase);
    app.press("save-draft").expect("save draft strip");
    app.wait_for("confirmation").expect("review again");
    app.press("confirm-continue").expect("confirm save");
    app.wait_for("Completed").expect("saved");
    app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
        .expect("clean state");
    assert_eq!(persisted(&paths).schema, Schema::Ice);
    assert!(paths.rime.join("rime_ice.custom.yaml").exists());
    assert!(
        !paths.rime.join("rime_ice.schema.yaml").exists(),
        "save shortcut must not install"
    );
}

#[test]
fn diagnostics_disclosure_and_preview_work_in_dark_reduced_motion_at_small_size() {
    let (_root, paths, mut app) = workbench();
    app.set_viewport(Size::new(px(800.0), px(640.0)))
        .expect("narrow window");
    app.set_environment("dark with reduced motion and larger text", |environment| {
        environment.color_scheme = nsh_engine::ColorScheme::Dark;
        environment.reduce_motion = true;
        environment.font_scale = 1.2;
    })
    .expect("accessibility preferences");
    assert!(!app.shows("Locations"));
    app.press("toggle-diagnostics").expect("open details");
    app.wait_for("Locations").expect("paths disclosed");
    app.press("toggle-diagnostics").expect("close details");
    app.wait_for_gone("Locations", Duration::from_secs(2))
        .expect("details hidden");
    app.press("nav-appearance").expect("appearance navigation");
    wait_for_navigation(&mut app, "nav-appearance", "Candidate window");
    app.wait_for("candidate-preview").expect("layout preview");
    assert!(app.shows("是"));
    assert!(!app.shows("使"));
    app.press("candidate-count-9").expect("nine candidates");
    app.wait_for("诗").expect("preview follows selection");
    assert!(!paths.rime.exists(), "preview must not apply settings");
}

#[test]
fn actual_root_confirms_updates_and_cancel_does_not_run_anything() {
    let (_root, paths, mut app) = workbench();
    app.press("update-all").expect("request update");
    app.wait_for("confirmation").expect("explicit confirmation");
    assert!(app
        .screen()
        .texts()
        .iter()
        .any(|text| text.contains("Install or update all components")));
    assert!(app.shows("Preserve data & run"));
    assert!(app.shows("Discard user data and continue"));
    app.press("confirm-cancel").expect("cancel confirmation");
    app.wait_for_gone("confirmation", Duration::from_secs(2))
        .expect("confirmation dismissed");
    assert!(!paths.rime.exists(), "cancel must not download or install");
}

#[test]
fn actual_root_edits_settings_then_saves_without_redundant_confirmation() {
    let (_root, paths, mut app) = workbench();
    settings_panel(&mut app, "settings-network", "mirror");
    app.press("mirror").expect("change mirror preference");
    assert!(
        !persisted(&paths).use_mirror,
        "draft must not write immediately"
    );
    app.press("save-draft").expect("save request");
    assert!(!app.shows("confirmation"));
    app.wait_for("Completed")
        .expect("shared core save finished");
    assert!(persisted(&paths).use_mirror);
    assert!(
        !paths.rime.exists(),
        "saving a non-patch setting must not install anything"
    );
}

#[test]
fn actual_root_exclusion_crud_and_errors_use_temporary_configuration() {
    let (_root, paths, mut app) = workbench();
    settings_panel(&mut app, "settings-files", "exclusion-input");
    app.type_text("exclusion-input", "personal.txt")
        .expect("type exclusion");
    app.press("save-exclusion").expect("add rule");
    app.wait_until("exclusion saved", Duration::from_secs(5), |screen| {
        screen.shows("personal.txt")
    })
    .expect("saved rule shown");
    let config = persisted(&paths);
    let index = config
        .exclude_files
        .iter()
        .position(|pattern| pattern == "personal.txt")
        .expect("persisted rule");
    app.press(&format!("edit-exclusion-{index}"))
        .expect("edit rule");
    app.clear("exclusion-input").expect("clear rule");
    app.type_text("exclusion-input", "personal-*.txt")
        .expect("replacement rule");
    app.press("save-exclusion").expect("save edited rule");
    app.wait_until("edited rule saved", Duration::from_secs(5), |screen| {
        screen.shows("personal-*.txt")
    })
    .expect("edited rule");
    app.press(&format!("remove-exclusion-{index}"))
        .expect("remove rule");
    app.wait_for_gone("personal-*.txt", Duration::from_secs(5))
        .expect("removed rule");
    assert!(!persisted(&paths)
        .exclude_files
        .iter()
        .any(|pattern| pattern.starts_with("personal")));
}

#[test]
fn actual_root_exports_real_completion_through_native_save_dialog() {
    let (root, _paths, mut app) = workbench();
    let target = root.path().join("snout.fish");
    app.on_save_dialog(Some(target.clone()))
        .expect("native save dialog response");
    settings_panel(&mut app, "settings-files", "export-fish");
    app.press("export-fish").expect("export completion");
    app.wait_for("Completed").expect("export worker completed");
    assert_eq!(
        std::fs::read_to_string(target).expect("completion file"),
        snout::cli::completion_script(snout::cli::CompletionShell::Fish)
    );
}

#[test]
fn invalid_exclusion_remains_editable_after_worker_rejects_it() {
    let (_root, paths, mut app) = workbench();
    settings_panel(&mut app, "settings-files", "exclusion-input");
    let original = persisted(&paths).exclude_files;
    app.type_text("exclusion-input", "[")
        .expect("invalid regex");
    app.press("save-exclusion").expect("submit rule");
    app.wait_for("invalid exclude pattern: [")
        .expect("shared validation error");
    assert_eq!(
        app.screen().input_text("exclusion-input").expect("input"),
        Some("[")
    );
    assert_eq!(persisted(&paths).exclude_files, original);
    app.clear("exclusion-input").expect("correct rule");
    app.type_text("exclusion-input", "personal.txt")
        .expect("valid replacement");
    app.press("save-exclusion").expect("save correction");
    app.wait_for("Completed").expect("correction saved");
    assert!(persisted(&paths)
        .exclude_files
        .iter()
        .any(|pattern| pattern == "personal.txt"));
    assert_eq!(
        app.screen().input_text("exclusion-input").expect("input"),
        Some("")
    );
}

#[test]
fn invalid_settings_keep_draft_and_do_not_open_save_confirmation() {
    let (_root, paths, mut app) = workbench();
    settings_panel(&mut app, "settings-automation", "countdown");
    app.clear("countdown").expect("clear countdown");
    app.type_text("countdown", "99").expect("invalid countdown");
    app.press("save-draft").expect("request save");
    assert!(!app.shows("confirmation"));
    assert_eq!(
        app.screen().input_text("countdown").expect("input"),
        Some("99")
    );
    assert_ne!(persisted(&paths).auto_update_countdown, 99);
    app.press("discard-draft").expect("revert draft");
    assert_ne!(
        app.screen().input_text("countdown").expect("input"),
        Some("99")
    );
}

#[test]
fn candidate_override_and_scheme_default_use_one_apply_action() {
    let (_root, paths, mut app) = workbench();
    navigate(&mut app, "nav-appearance", "Candidate window");
    app.press("candidate-count-5").unwrap();
    app.press("apply-candidate").unwrap();
    app.wait_for("Applied").unwrap();
    assert_eq!(
        snout::custom::candidate_page_size(&paths.rime, Schema::WanxiangBase).unwrap(),
        Some(5)
    );
    app.press("candidate-count-default").unwrap();
    app.press("apply-candidate").unwrap();
    app.wait_until("default persisted", Duration::from_secs(5), |_| {
        snout::custom::candidate_page_size(&paths.rime, Schema::WanxiangBase).ok() == Some(None)
    })
    .unwrap();
    assert!(!app.shows("reset-candidate"));
}

#[test]
fn candidate_read_failure_can_recover_a_quoted_override_and_restore_the_default() {
    let (_root, paths, mut app) = workbench();
    std::fs::create_dir_all(&paths.rime).unwrap();
    let file = paths.rime.join("wanxiang.custom.yaml");
    std::fs::write(&file, "patch: [broken").unwrap();
    app.press("toggle-diagnostics").unwrap();
    app.wait_for("refresh-status").unwrap();
    app.press("refresh-status").unwrap();
    app.wait_for("Completed").unwrap();
    navigate(&mut app, "nav-appearance", "Candidate window");
    app.wait_for("Could not read the saved candidate count.")
        .unwrap();
    assert!(!app.screen().matches("candidate-count-default").unwrap());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "patch: [broken");
    std::fs::write(
        &file,
        "patch:\n  menu/page_size: '7'\n  personal/value: mine\n",
    )
    .unwrap();
    app.press("retry-candidate-read").unwrap();
    app.wait_for("Wanxiang (Base) · Saved count: 7").unwrap();
    assert!(app.screen().selected("candidate-count-7").unwrap());
    app.press("candidate-count-default").unwrap();
    app.wait_for("Not applied").unwrap();
    app.press("apply-candidate").unwrap();
    app.wait_for("Applied").unwrap();
    let updated = std::fs::read_to_string(file).unwrap();
    assert!(updated.contains("personal/value: mine"));
    assert!(!updated.contains("menu/page_size"));
}

#[test]
fn candidate_shortcuts_respect_the_current_page_and_explicit_apply() {
    let (_root, paths, mut app) = workbench();
    navigate(&mut app, "nav-appearance", "Candidate window");
    app.press_key("alt+7").unwrap();
    app.wait_for("Not applied").unwrap();
    assert!(app.screen().selected("candidate-count-7").unwrap());
    assert!(!paths.rime.exists());

    settings_panel(&mut app, "settings-network", "mirror");
    app.press("mirror").unwrap();
    app.press_key("alt+2").unwrap();
    app.press_key("alt+enter").unwrap();
    navigate(&mut app, "nav-appearance", "Candidate window");
    assert!(app.screen().selected("candidate-count-7").unwrap());
    app.press_key("alt+enter").unwrap();
    assert!(!paths.rime.exists());
    app.press("discard-draft").unwrap();
    app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
        .unwrap();
    app.press_key("alt+enter").unwrap();
    app.wait_for("Wanxiang (Base) · Saved count: 7").unwrap();
    app.press_key("alt+0").unwrap();
    app.wait_for("Not applied").unwrap();
    app.press_key("alt+enter").unwrap();
    app.wait_for("Wanxiang (Base) · Scheme default").unwrap();
    assert_eq!(
        snout::custom::candidate_page_size(&paths.rime, Schema::WanxiangBase).unwrap(),
        None
    );
}

#[test]
fn candidate_radio_keys_preview_and_restore_without_writing() {
    let (_root, paths, mut app) = workbench();
    app.set_environment("full keyboard navigation", |env| {
        env.os = nsh_core::platform::Os::MacOs
    })
    .unwrap();
    navigate(&mut app, "nav-appearance", "Candidate window");
    app.press_key("shift+tab").unwrap(); // status
    app.press_key("shift+tab").unwrap(); // selected candidate count
    app.press_key("right").unwrap();
    app.wait_for("Not applied").unwrap();
    assert!(app.screen().selected("candidate-count-1").unwrap());
    app.press_key("left").unwrap();
    app.wait_for_gone("candidate-feedback", Duration::from_secs(2))
        .unwrap();
    assert!(app.screen().selected("candidate-count-default").unwrap());
    assert!(!paths.rime.exists());
}

#[test]
fn json_export_matches_shared_report_for_real_failed_operation() {
    let (root, paths, mut app) = workbench_with(|config| {
        config.schema = Schema::Frost;
        config.github_token = "never-export-this-token".into();
    });
    app.press("update-scheme").expect("scheme update request");
    app.wait_for("confirmation").unwrap();
    app.press("confirm-continue")
        .expect("confirm real core dispatch");
    app.wait_for("Needs attention")
        .expect("unsupported standalone dictionary fails visibly");
    app.press("toggle-json").unwrap();
    app.wait_for("report-json").unwrap();
    let displayed = app
        .screen()
        .input_text("report-json")
        .expect("report field")
        .expect("JSON report")
        .to_string();
    let target = root.path().join("report.json");
    app.on_save_dialog(Some(target.clone()))
        .expect("native save dialog response");
    app.press("export-json").expect("export shared JSON");
    app.wait_for("Completed").expect("export completed");
    let content = std::fs::read_to_string(target).expect("JSON export");
    assert_eq!(content, displayed);
    let report: serde_json::Value = serde_json::from_str(&content).expect("structured report");
    assert_eq!(report["command"], "scheme");
    assert_eq!(report["ok"], false);
    assert_eq!(report["schema_version"], 1);
    assert!(!content.contains("never-export-this-token"));
    navigate(&mut app, "nav-appearance", "Candidate window");
    assert!(!app.screen().matches("operation-timeline").unwrap());
    navigate(&mut app, "nav-activity", "Activity");
    app.wait_for("operation-timeline").unwrap();
    assert!(
        !paths.rime.exists(),
        "unsupported component must not install anything"
    );
}

#[test]
fn countdown_can_be_cancelled_and_hooks_are_explicit_before_any_update() {
    let (_root, paths, mut app) = workbench_with(|config| {
        config.auto_update = true;
        config.auto_update_countdown = 60;
        config.pre_update_hook = "printf hook-must-not-run".into();
    });
    app.wait_for("Not now").expect("visible startup countdown");
    app.press("cancel-countdown")
        .expect("cancel automatic update");
    app.wait_for_gone("Not now", Duration::from_secs(2))
        .expect("countdown stopped");
    app.press("update-all").expect("manual request");
    app.wait_for("confirmation").expect("hook confirmation");
    assert!(app.screen().texts().iter().any(|text| text
        .contains("Warning: configured hooks execute local commands.")
        && text.contains("printf hook-must-not-run")));
    assert!(app.shows("Discard user data and continue"));
    app.press("confirm-cancel")
        .expect("cancel instead of execute hooks");
    assert!(!paths.rime.exists());
}

#[test]
fn navigation_waits_for_a_queued_engine_event_before_querying_page_controls() {
    let (_root, paths, mut app) = workbench();
    let (entered, blocked) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    app.engine().control().flush(move |_| {
        let _ = entered.send(());
        let _ = released.recv_timeout(Duration::from_secs(5));
    });
    blocked
        .recv_timeout(Duration::from_secs(5))
        .expect("engine queue gated before navigation");
    app.press("nav-settings")
        .expect("press only submits the navigation event");
    assert!(
        app.shows("Selected scheme"),
        "the queued navigation has not run yet"
    );
    assert_eq!(
        app.screen().matches("countdown"),
        Ok(false),
        "press returning is not a render barrier"
    );
    release
        .send(())
        .expect("release the engine without a sleep or retry press");
    wait_for_navigation(&mut app, "nav-settings", "General");
    app.press("settings-automation").unwrap();
    app.wait_for("countdown").unwrap();
    app.clear("countdown")
        .expect("settings input is now mounted");
    app.type_text("countdown", "99")
        .expect("real input interaction after navigation commit");
    app.wait_until("draft input rendered", Duration::from_secs(5), |screen| {
        screen.input_text("countdown") == Ok(Some("99"))
    })
    .expect("real component re-render after editing");
    assert_ne!(persisted(&paths).auto_update_countdown, 99);
    assert!(!paths.rime.exists());
}

#[test]
fn unavailable_engine_skin_controls_are_hidden_in_preview() {
    let (_root, _paths, mut app) = workbench();
    navigate(&mut app, "nav-appearance", "Candidate window");
    assert!(!app.shows("Fcitx5 themes"));
    assert!(!app.shows("Built-in skin patches"));
    navigate(&mut app, "nav-settings", "General");
    assert!(!app.shows("Default skin patch key"));
}

#[test]
fn maintenance_actions_are_scoped_and_configuration_has_one_commit_area() {
    let (_root, _paths, mut app) = workbench();
    assert!(app.screen().matches("update-all").unwrap());
    app.press("switch-scheme").unwrap();
    app.wait_for("Choose a scheme").unwrap();
    navigate(&mut app, "nav-overview", "Selected scheme");
    assert!(!app.screen().matches("browse-schemes").unwrap());
    assert!(!app.screen().matches("open-appearance").unwrap());
    for (page, title) in [
        ("nav-schemes", "Choose a scheme"),
        ("nav-appearance", "Candidate window"),
        ("nav-settings", "General"),
        ("nav-activity", "Activity"),
    ] {
        navigate(&mut app, page, title);
        assert!(!app.screen().matches("update-all").unwrap(), "{page}");
        assert!(!app.screen().matches("save-settings").unwrap());
        assert!(!app.screen().matches("save-scheme").unwrap());
    }
    settings_panel(&mut app, "settings-network", "mirror");
    app.press("mirror").unwrap();
    app.wait_for("save-draft").unwrap();
    app.press("mirror").unwrap();
    app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
        .unwrap();
}

#[test]
fn unapplied_candidate_survives_save_and_global_draft_blocks_apply() {
    let (_root, paths, mut app) = workbench();
    navigate(&mut app, "nav-appearance", "Candidate window");
    assert!(!app.screen().enabled("apply-candidate").unwrap());
    app.press("candidate-count-7").unwrap();
    settings_panel(&mut app, "settings-network", "mirror");
    app.press("mirror").unwrap();
    app.wait_for("save-draft").unwrap();
    navigate(&mut app, "nav-appearance", "Candidate window");
    app.wait_for("Save or revert configuration first").unwrap();
    assert!(!app.screen().enabled("apply-candidate").unwrap());
    app.press("save-draft").unwrap();
    app.wait_for("Completed").unwrap();
    app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
        .unwrap();
    assert!(app.screen().enabled("apply-candidate").unwrap());
    app.press("apply-candidate").unwrap();
    app.wait_for("Applied").unwrap();
    assert_eq!(
        snout::custom::candidate_page_size(&paths.rime, Schema::WanxiangBase).unwrap(),
        Some(7)
    );
}

#[test]
fn combined_install_has_one_confirmation_and_preview_keeps_unsaved_draft() {
    let (_root, paths, mut app) = workbench();
    settings_panel(&mut app, "settings-network", "mirror");
    app.press("mirror").unwrap();
    app.wait_for("save-draft").unwrap();
    navigate(&mut app, "nav-schemes", "Choose a scheme");
    app.wait_for("Save only").unwrap();
    app.press("schema-Ice").unwrap();
    app.press("initialize-scheme").unwrap();
    app.wait_for("confirmation").unwrap();
    assert!(app
        .screen()
        .texts()
        .iter()
        .any(|text| text.contains("Unsaved settings will be saved first.")));
    assert!(app
        .screen()
        .texts()
        .iter()
        .any(|text| text.contains(paths.rime.to_str().unwrap())));
    app.press("confirm-continue").unwrap();
    app.wait_for("Needs attention").unwrap();
    assert!(app.screen().selected("nav-activity").unwrap());
    assert!(app.screen().matches("unsaved-changes").unwrap());
    assert_eq!(persisted(&paths).schema, Schema::WanxiangBase);
    assert!(!persisted(&paths).use_mirror);
    assert!(!paths.rime.exists());
}

#[test]
fn keyboard_revert_restores_focus_before_the_commit_area_disappears() {
    let (_root, _paths, mut app) = workbench();
    app.set_environment("full keyboard navigation", |env| {
        env.os = nsh_core::platform::Os::MacOs
    })
    .unwrap();
    settings_panel(&mut app, "settings-network", "mirror");
    app.press("mirror").unwrap();
    app.wait_for("save-draft").unwrap();
    // Start from the end: operation status, Save, then Revert.
    app.press_key("shift+tab").unwrap();
    app.press_key("shift+tab").unwrap();
    app.press_key("shift+tab").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
        .unwrap();
    // Revert returned focus to Settings in the sidebar. Its previous stop is Appearance.
    app.press_key("shift+tab").unwrap();
    app.press_key("enter").unwrap();
    wait_for_navigation(&mut app, "nav-appearance", "Candidate window");
}

fn focus_save_only_and_confirm(app: &mut Headless) {
    app.set_environment("full keyboard navigation", |env| {
        env.os = nsh_core::platform::Os::MacOs
    })
    .unwrap();
    app.press_key("shift+tab").unwrap(); // status
    app.press_key("shift+tab").unwrap(); // install
    app.press_key("shift+tab").unwrap(); // save only
    app.press_key("enter").unwrap();
    app.wait_for("confirmation").unwrap();
    app.press("confirm-continue").unwrap();
}

#[test]
fn confirmed_save_restores_focus_to_retained_install_button() {
    let (_root, _paths, mut app) = workbench_with(|config| config.model_patch_enabled = true);
    navigate(&mut app, "nav-schemes", "Choose a scheme");
    app.press("schema-Ice").unwrap();
    app.wait_for("Save only").unwrap();
    focus_save_only_and_confirm(&mut app);
    app.wait_for("Completed").unwrap();
    app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
        .unwrap();
    app.wait_until(
        "focus returned to install",
        Duration::from_secs(2),
        |screen| {
            let target = screen.press_target("initialize-scheme").unwrap();
            screen.commands().iter().any(|(node, command)| {
                Some(*node) == target && matches!(command, nsh_core::Command::Focus)
            })
        },
    )
    .unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("confirmation").unwrap();
    app.press_key("escape").unwrap();
}

#[test]
fn confirmed_save_does_not_reclaim_focus_after_user_navigates() {
    let (_root, _paths, mut app) = workbench_with(|config| config.model_patch_enabled = true);
    navigate(&mut app, "nav-schemes", "Choose a scheme");
    app.press("schema-Ice").unwrap();
    app.wait_for("Save only").unwrap();
    focus_save_only_and_confirm(&mut app);
    navigate(&mut app, "nav-settings", "General");
    app.wait_for("Completed").unwrap();
    app.wait_for_gone("unsaved-changes", Duration::from_secs(2))
        .unwrap();
    let target = app.screen().press_target("nav-settings").unwrap();
    assert!(!app.screen().commands().iter().any(
        |(node, command)| Some(*node) == target && matches!(command, nsh_core::Command::Focus)
    ));
    assert!(app.screen().selected("nav-settings").unwrap());
}
