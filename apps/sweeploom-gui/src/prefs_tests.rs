//! Tests for the persisted preferences.

use super::*;

#[test]
fn round_trip_json() {
    let root = std::env::temp_dir().join(format!("sweeploom-prefs-{}", std::process::id()));
    let _ = fs::create_dir_all(&root);
    let path = root.join("prefs.json");
    let prefs = Prefs {
        theme: ThemeMode::Light,
        ui_scale: 1.15,
        tray_enabled: false,
        power: PowerMode::Low,
        quick_fill: false,
        quick_fill_hotkey: "Ctrl+Shift+F5".to_owned(),
        fill_single_directly: false,
        tray_meter: true,
        watch_live: false,
        watch_background: true,
        watch_agents: AgentMode::Quiet,
        rewind: crate::prefs_rewind::RewindPrefs {
            window: crate::prefs_rewind::RewindWindow::Min30,
            tray: crate::prefs_rewind::TrayMode::Clear,
            ..Default::default()
        },
        ..Prefs::default()
    };
    prefs.save(&path);
    let loaded = Prefs::load(&path);
    let _ = fs::remove_dir_all(&root);
    assert_eq!(loaded.rewind, prefs.rewind);
    assert_eq!(loaded.watch_agents, AgentMode::Quiet);
    assert_eq!(loaded.theme, ThemeMode::Light);
    assert!((loaded.ui_scale - 1.15).abs() < f32::EPSILON);
    assert!(!loaded.tray_enabled);
    assert_eq!(loaded.power, PowerMode::Low);
    assert!(!loaded.quick_fill);
    assert_eq!(loaded.quick_fill_hotkey, "Ctrl+Shift+F5");
    assert!(!loaded.fill_single_directly);
    assert!(loaded.tray_meter);
    assert!(!loaded.watch_live && loaded.watch_background);
}

#[test]
fn old_file_without_quick_fill_keys_still_loads() {
    let json = r#"{"theme":"dark","ui_scale":1.0,"tray_enabled":true,"power":"low"}"#;
    let prefs: Prefs = serde_json::from_str(json).unwrap();
    assert_eq!(prefs.theme, ThemeMode::Dark);
    assert_eq!(prefs.power, PowerMode::Low);
    assert!(prefs.quick_fill);
    assert_eq!(prefs.quick_fill_hotkey, DEFAULT_HOTKEY);
    assert!(prefs.fill_single_directly);
    assert_eq!(prefs.tray_meter, cfg!(target_os = "macos"));
    assert!(prefs.watch_live, "Watch is on unless the user turns it off");
    assert!(!prefs.watch_background);
    assert_eq!(
        prefs.watch_agents,
        AgentMode::Group,
        "agent activity is grouped"
    );
}

#[test]
fn missing_power_keeps_theme_and_defaults_to_balanced() {
    let json = r#"{"theme":"light","ui_scale":1.3,"tray_enabled":false}"#;
    let prefs: Prefs = serde_json::from_str(json).unwrap();
    assert_eq!(prefs.theme, ThemeMode::Light);
    assert!(!prefs.tray_enabled);
    assert_eq!(prefs.power, PowerMode::Balanced);
}

#[test]
fn unknown_power_does_not_reset_prefs() {
    let json = r#"{"theme":"dark","ui_scale":1.0,"tray_enabled":true,"power":"turbo"}"#;
    let prefs: Prefs = serde_json::from_str(json).unwrap();
    assert_eq!(prefs.theme, ThemeMode::Dark);
    assert!(prefs.tray_enabled);
    assert_eq!(prefs.power, PowerMode::Balanced);
}

#[test]
fn cyberpunk_round_trips_without_resetting_power() {
    let json = r#"{"theme":"cyberpunk","ui_scale":1.0,"tray_enabled":true,"power":"low"}"#;
    let prefs: Prefs = serde_json::from_str(json).unwrap();
    assert_eq!(prefs.theme, ThemeMode::Cyberpunk);
    assert_eq!(prefs.theme.label(), "Cyberpunk");
    assert_eq!(prefs.power, PowerMode::Low);
}

#[test]
fn power_modes_cap_sampling_repaints_and_folder_walks() {
    assert_eq!(PowerMode::Low.sample_interval(), Duration::from_secs(8));
    assert_eq!(PowerMode::Low.repaint_interval(), Duration::from_secs(2));
    assert_eq!(PowerMode::Low.measure_batch(), 1);
    assert!(PowerMode::Low.measures_on_projects_only());
    assert_eq!(
        PowerMode::Balanced.sample_interval(),
        Duration::from_secs(3)
    );
    assert_eq!(
        PowerMode::Balanced.repaint_interval(),
        Duration::from_secs(1)
    );
    assert_eq!(PowerMode::Balanced.measure_batch(), 1);
    assert!(PowerMode::Balanced.measures_on_projects_only());
    assert_eq!(PowerMode::High.sample_interval(), Duration::from_secs(1));
    assert_eq!(
        PowerMode::High.repaint_interval(),
        Duration::from_millis(200)
    );
    assert_eq!(PowerMode::High.measure_batch(), 8);
    assert!(!PowerMode::High.measures_on_projects_only());
}
