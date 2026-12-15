//! Tests for the Vault 2 preferences: lenient fields, clamping, version and atomic save.

use super::*;

fn load_text(text: &str) -> Prefs {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "sweeploom-prefs-vault-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("prefs.json");
    fs::write(&path, text).unwrap();
    let prefs = Prefs::load(&path);
    let _ = fs::remove_dir_all(&root);
    prefs
}

#[test]
fn a_version_one_file_gets_every_default_and_keeps_its_theme() {
    let prefs =
        load_text(r#"{"theme":"light","ui_scale":1.15,"tray_enabled":false,"power":"low"}"#);
    assert_eq!(prefs.theme, ThemeMode::Light);
    assert!(!prefs.tray_enabled);
    assert_eq!(prefs.version, 1, "a missing version means 1");
    assert_eq!(prefs.vault, VaultPrefs::default());
    assert_eq!(prefs.vault.vault_idle_min, 30);
    assert!(prefs.vault.vault_lock_on_os_lock && !prefs.vault.vault_lock_on_quit);
    assert_eq!(
        (prefs.vault.vault_clip_s, prefs.vault.vault_reveal_s),
        (30, 20)
    );
    assert!(prefs.vault.drives_auto && prefs.vault.lock_master && !prefs.vault.lock_test_mode);
}

#[test]
fn the_rotation_card_state_is_saved_and_a_bad_value_starts_over() {
    assert_eq!(
        Prefs::default().vault.rotate_offer,
        RotateOffer::Idle,
        "the card waits for the first rewrite"
    );
    for (text, want) in [
        ("pending", RotateOffer::Pending),
        ("done", RotateOffer::Done),
    ] {
        let prefs = load_text(&format!(
            r#"{{"theme":"dark","ui_scale":1.0,"tray_enabled":true,"rotate_offer":"{text}"}}"#
        ));
        assert_eq!(prefs.vault.rotate_offer, want);
    }
    for bad in [r#""later""#, "7", "null"] {
        let prefs = load_text(&format!(
            r#"{{"theme":"light","ui_scale":1.0,"tray_enabled":true,"rotate_offer":{bad}}}"#
        ));
        assert_eq!(prefs.vault.rotate_offer, RotateOffer::Idle, "{bad}");
        assert_eq!(prefs.theme, ThemeMode::Light, "the theme survives");
    }
}

#[test]
fn an_unknown_tray_style_becomes_the_platform_default() {
    let prefs =
        load_text(r#"{"theme":"dark","ui_scale":1.0,"tray_enabled":true,"tray_style":"hologram"}"#);
    let want = if cfg!(windows) {
        TrayStyle::Panel
    } else {
        TrayStyle::Native
    };
    assert_eq!(prefs.vault.tray_style, want);
    assert_eq!(prefs.theme, ThemeMode::Dark);
    let classic =
        load_text(r#"{"theme":"dark","ui_scale":1.0,"tray_enabled":true,"tray_style":"native"}"#);
    assert_eq!(classic.vault.tray_style, TrayStyle::Native);
}

#[test]
fn out_of_range_numbers_are_clamped_and_the_theme_survives() {
    let prefs = load_text(
        r#"{"theme":"cyberpunk","ui_scale":1.0,"tray_enabled":true,
            "vault_clip_s":9000,"vault_reveal_s":0,"gen_length":2,"gen_word_count":99,
            "drives_keep_days":0,"vault_idle_min":20}"#,
    );
    assert_eq!(prefs.theme, ThemeMode::Cyberpunk);
    assert_eq!(prefs.vault.vault_clip_s, 300);
    assert_eq!(prefs.vault.vault_reveal_s, 5);
    assert_eq!(prefs.vault.gen_length, 8);
    assert_eq!(prefs.vault.gen_word_count, 10);
    assert_eq!(prefs.vault.drives_keep_days, 1);
    assert_eq!(
        prefs.vault.vault_idle_min, 15,
        "20 minutes snaps to the nearest choice"
    );
}

#[test]
fn a_wrong_typed_number_costs_only_that_field() {
    for bad in [r#""30""#, "-1", "null", "{}", "[1]", "2.5", "true"] {
        let text = format!(
            r#"{{"theme":"light","ui_scale":1.0,"tray_enabled":true,"vault_clip_s":{bad},"vault_reveal_s":45}}"#
        );
        let prefs = load_text(&text);
        assert_eq!(prefs.vault.vault_clip_s, 30, "{bad}");
        assert_eq!(
            prefs.vault.vault_reveal_s, 45,
            "the neighbour is kept: {bad}"
        );
        assert_eq!(prefs.theme, ThemeMode::Light, "{bad}");
    }
}

#[test]
fn a_wrong_typed_switch_keeps_its_default_and_the_theme() {
    for bad in [r#""yes""#, "1", "null", "{}"] {
        let text = format!(
            r#"{{"theme":"dark","ui_scale":1.0,"tray_enabled":true,"lock_test_mode":{bad},"lock_master":{bad}}}"#
        );
        let prefs = load_text(&text);
        assert!(!prefs.vault.lock_test_mode, "{bad}");
        assert!(prefs.vault.lock_master, "{bad}");
        assert_eq!(prefs.theme, ThemeMode::Dark);
    }
}

#[test]
fn saves_write_version_two_and_keep_every_vault_setting() {
    let root = std::env::temp_dir().join(format!("sweeploom-prefs-save-{}", std::process::id()));
    let path = root.join("prefs.json");
    let mut prefs = Prefs::default();
    prefs.vault.vault_idle_min = 60;
    prefs.vault.gen_words = true;
    prefs.vault.lock_test_mode = true;
    prefs.vault.tray_style = TrayStyle::Native;
    prefs.version = 1;
    prefs.save(&path);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"version\": 2") && text.contains("\"tray_style\": \"native\""));
    assert!(!path.with_extension("json.tmp").exists());
    let loaded = Prefs::load(&path);
    let _ = fs::remove_dir_all(&root);
    assert_eq!(loaded.version, 2);
    assert_eq!(loaded.vault, prefs.vault);
    assert_eq!(loaded.theme, prefs.theme);
}

#[test]
fn an_interrupted_save_leaves_the_old_file_and_no_partial_one() {
    let root = std::env::temp_dir().join(format!("sweeploom-prefs-crash-{}", std::process::id()));
    let path = root.join("prefs.json");
    let mut first = Prefs::default();
    first.vault.lock_test_mode = true;
    first.save(&path);
    let before = fs::read(&path).unwrap();
    let mut second = Prefs::default();
    second.vault.lock_test_mode = false;
    let result = second.save_with(&path, |file, bytes| {
        file.write_all(&bytes[..bytes.len() / 2])?;
        Err(io::Error::other("disk full"))
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), before, "the old file is intact");
    assert!(
        !path.with_extension("json.tmp").exists(),
        "no temp file is left"
    );
    assert!(Prefs::load(&path).vault.lock_test_mode);
    let _ = fs::remove_dir_all(&root);
}
