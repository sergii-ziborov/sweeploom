//! I.1 B 12: settings round trip, `.bad` handling, limits and every validation rule of B.3.

use std::fs;
use std::path::Path;

use crate::config::{DriveConfig, DriveKey, DriveSyncConfig, LIMITS, LocalConfig, VERSION};
use crate::config_check::{
    Field, check_config, check_drive, check_rel_dir, default_target, targets_overlap,
};
use crate::config_file::{
    ConfigError, load_config, load_local, parse_config, save_config, save_local,
};
use crate::types::{ConflictRule, Job, Mode, Source};

const SAMPLE: &str = r#"{ "version": 1,
  "drives": [ {
    "id": "d-5f2c41d0", "name": "Backup-64",
    "key": { "serial": 2050824688, "marker": "5f2c41d0-7a6b-4e81-9a3d-0123456789ab",
             "label": "BACKUP-64", "fs": "exFAT", "size": 64021856256, "serial_only": false },
    "root_dir": "SweepLoom Sync",
    "auto_start": true, "lock_on_removal": false, "lock_vault_on_removal": true,
    "jobs": [ { "id": "j-1a2b3c4d", "name": "Work", "source": { "folder": "C:\\Users\\me\\Documents\\Work" },
                "target": "Work", "mode": "copy", "excludes": ["Thumbs.db", "~$*"],
                "conflict": "keep_both", "keep_versions": true, "verify": false, "enabled": true },
              { "id": "j-vault", "name": "Vault", "source": "vault", "target": "", "mode": "copy",
                "excludes": [], "conflict": "source_wins", "keep_versions": true, "verify": true, "enabled": true } ] } ] }"#;

fn folder_job(id: &str, target: &str) -> Job {
    let source = if cfg!(windows) {
        "C:\\Users\\me\\Documents"
    } else {
        "/home/me/Documents"
    };
    Job {
        id: id.into(),
        name: target.into(),
        source: Source::Folder(Path::new(source).join(target)),
        target: target.into(),
        mode: Mode::Copy,
        excludes: Vec::new(),
        conflict: ConflictRule::KeepBoth,
        keep_versions: true,
        verify: false,
        enabled: true,
        cloud_files: false,
    }
}

fn drive(jobs: Vec<Job>) -> DriveConfig {
    DriveConfig {
        id: "d-1".into(),
        name: "Backup".into(),
        key: DriveKey {
            serial: 1,
            marker: uuid::Uuid::nil(),
            label: "B".into(),
            fs: "exFAT".into(),
            size: 1,
            serial_only: false,
            serial_history: Vec::new(),
        },
        root_dir: "SweepLoom Sync".into(),
        auto_start: true,
        lock_on_removal: false,
        lock_vault_on_removal: true,
        jobs,
    }
}

#[test]
fn the_sample_file_of_the_spec_parses_and_round_trips() {
    let config = parse_config(SAMPLE).unwrap();
    assert_eq!(config.version, VERSION);
    let d = &config.drives[0];
    assert_eq!(d.key.serial, 2_050_824_688);
    assert!(d.auto_start && !d.lock_on_removal && d.lock_vault_on_removal);
    assert_eq!(
        d.jobs[0].source,
        Source::Folder("C:\\Users\\me\\Documents\\Work".into())
    );
    assert_eq!(
        (d.jobs[0].mode, d.jobs[0].conflict),
        (Mode::Copy, ConflictRule::KeepBoth)
    );
    assert!(!d.jobs[0].cloud_files, "a missing field means off");
    assert_eq!(d.jobs[1].source, Source::Vault);
    let again = parse_config(&serde_json::to_string(&config).unwrap()).unwrap();
    assert_eq!(again, config);
    assert_eq!((LIMITS.drives, LIMITS.jobs, LIMITS.excludes), (16, 32, 64));
}

#[test]
fn save_and_load_round_trip_through_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cfg").join("drive-sync.json");
    let config = DriveSyncConfig {
        version: VERSION,
        drives: vec![drive(vec![folder_job("j-1", "Work")])],
    };
    save_config(&path, &config).unwrap();
    let loaded = load_config(&path).unwrap();
    assert_eq!(
        (loaded.config, loaded.damaged, loaded.problems.len()),
        (config, None, 0)
    );
    assert!(!path.with_file_name("drive-sync.json.tmp").exists());
    let missing = load_config(&dir.path().join("none.json")).unwrap();
    assert!(missing.config.drives.is_empty() && missing.damaged.is_none());
    let mut local = LocalConfig {
        version: VERSION,
        ..LocalConfig::default()
    };
    local
        .guid_paths
        .insert("d-1".into(), "\\\\?\\Volume{x}\\".into());
    let lpath = dir.path().join("drive-sync.local.json");
    save_local(&lpath, &local).unwrap();
    assert_eq!(load_local(&lpath), local);
    assert_eq!(load_local(&dir.path().join("x")).version, VERSION);
}

#[test]
fn a_corrupt_or_newer_file_is_renamed_to_bad_and_settings_start_empty() {
    let dir = tempfile::tempdir().unwrap();
    for text in [
        "{ \"version\": 1, \"drives\": [ {",
        "{\"version\": 7, \"drives\": []}",
    ] {
        let path = dir.path().join("drive-sync.json");
        fs::write(&path, text).unwrap();
        let loaded = load_config(&path).unwrap();
        assert!(loaded.config.drives.is_empty());
        assert_eq!(
            loaded.damaged.as_deref(),
            Some(dir.path().join("drive-sync.json.bad").as_path())
        );
        assert!(!path.exists());
    }
    assert_eq!(
        parse_config("{\"version\": 7}"),
        Err(ConfigError::Version(7))
    );
    let err = parse_config("{\"version\": 1, \"drives\": [ { \"id\": 5 } ] }").unwrap_err();
    assert!(matches!(err, ConfigError::Damaged { line: 1, .. }));
}

#[test]
fn a_file_that_only_fails_validation_is_kept_and_its_drive_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("drive-sync.json");
    let mut bad = drive(vec![folder_job("j-1", "Work")]);
    bad.root_dir = "..\\x".into();
    let config = DriveSyncConfig {
        version: VERSION,
        drives: vec![bad],
    };
    fs::write(&path, serde_json::to_string(&config).unwrap()).unwrap();
    let loaded = load_config(&path).unwrap();
    assert!(path.exists() && loaded.damaged.is_none());
    assert_eq!(loaded.problems[0].drive.as_deref(), Some("d-1"));
    assert_eq!(loaded.problems[0].field, Field::RootDir);
    assert!(
        save_config(&path, &config).is_err(),
        "invalid settings are never saved"
    );
}

#[test]
fn every_bad_folder_name_is_refused() {
    let long = "a".repeat(201);
    let deep = ["a"; 9].join("\\");
    for bad in [
        "",
        ".",
        "..\\x",
        "C:\\x",
        "\\x",
        "/x",
        ".sweeploom-sync",
        "a/.SweepLoom-Sync",
        "CON",
        "aux.txt",
        "x.",
        "x ",
        "a|b",
        "a\u{7}",
        "a\\\\b",
        long.as_str(),
        deep.as_str(),
    ] {
        assert!(check_rel_dir(bad).is_err(), "{bad:?}");
    }
    for good in [
        "SweepLoom Sync",
        "Work",
        "Work\\Raw",
        "a/b",
        "Фото",
        "con-tracts",
    ] {
        assert!(check_rel_dir(good).is_ok(), "{good:?}");
    }
}

#[test]
fn job_targets_on_one_drive_are_disjoint() {
    assert!(targets_overlap("Work", "work\\raw"));
    assert!(targets_overlap("a/b", "A\\B"));
    assert!(!targets_overlap("Work", "Workshop"));
    let d = drive(vec![
        folder_job("j-1", "Work"),
        folder_job("j-2", "work\\raw"),
    ]);
    let problems = check_drive(&d);
    assert_eq!(problems.len(), 1);
    assert_eq!(
        (problems[0].job.as_deref(), problems[0].field),
        (Some("j-2"), Field::Target)
    );
    let one = default_target(&Path::new("me").join("Documents"), &[]);
    let two = default_target(&Path::new("other").join("Documents"), &[one.as_str()]);
    assert_eq!((one.as_str(), two.as_str()), ("Documents", "Documents (2)"));
    let three = default_target(
        &Path::new("x").join("documents"),
        &["Documents", "Documents (2)"],
    );
    assert_eq!(three, "documents (3)");
}

#[test]
fn limits_ids_and_the_vault_job_are_enforced() {
    let mut many = drive(Vec::new());
    many.jobs = (0..=LIMITS.jobs)
        .map(|i| folder_job(&format!("j-{i}"), &format!("T{i}")))
        .collect();
    let mut job = folder_job("j-x", "X");
    job.excludes = vec!["*".into(); LIMITS.excludes + 1];
    let mut vault = folder_job("j-vault", "");
    vault.source = Source::Vault;
    vault.mode = Mode::Mirror;
    let mut dup = folder_job("bad id!", "Y");
    dup.target = "Z".into();
    let small = drive(vec![job, vault, dup]);
    let mut config = DriveSyncConfig {
        version: VERSION,
        drives: vec![many, small],
    };
    config
        .drives
        .extend((0..LIMITS.drives).map(|_| drive(Vec::new())));
    let fields: Vec<Field> = check_config(&config).into_iter().map(|p| p.field).collect();
    for want in [
        Field::Drives,
        Field::Jobs,
        Field::Excludes,
        Field::Mode,
        Field::Id,
    ] {
        assert!(fields.contains(&want), "{want:?} in {fields:?}");
    }
}

#[test]
fn adopting_a_serial_keeps_four_old_ones_and_old_files_still_load() {
    let mut key = drive(Vec::new()).key;
    for next in 2..=7 {
        key.adopt_serial(next);
    }
    assert_eq!(
        (key.serial, key.serial_history.clone()),
        (7, vec![6, 5, 4, 3])
    );
    key.adopt_serial(5);
    assert_eq!(
        (key.serial, key.serial_history.clone()),
        (5, vec![7, 6, 4, 3])
    );
    key.adopt_serial(5);
    assert_eq!(key.serial_history, vec![7, 6, 4, 3]);
    let config = parse_config(SAMPLE).unwrap();
    assert!(config.drives[0].key.serial_history.is_empty());
    let text = serde_json::to_string(&config).unwrap();
    assert!(
        !text.contains("serial_history"),
        "an empty list is not written"
    );
}
