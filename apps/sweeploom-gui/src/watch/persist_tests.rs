use super::*;

fn entry(name: &str, mtime_ms: u64, target: &str) -> StartupEntry {
    StartupEntry {
        name: name.to_owned(),
        mtime_ms,
        size: 100,
        target: Some(target.to_owned()),
        path: PathBuf::from(name),
    }
}

#[test]
fn the_first_command_is_the_program_part() {
    assert_eq!(
        first_command(r#""C:\Program Files\A\a.exe" --tray"#),
        r"C:\Program Files\A\a.exe"
    );
    assert_eq!(
        first_command(r"C:\Program Files\A\a.exe --tray"),
        r"C:\Program Files\A\a.exe"
    );
    assert_eq!(first_command("wscript.exe //B x.vbs"), "wscript.exe");
    assert_eq!(first_command("  start x"), "start");
}

#[test]
fn the_first_reading_only_records_the_baseline() {
    let mut base = Baselines::default();
    let reading = Reading {
        startup: Some(vec![entry(
            "evil.cmd",
            1,
            r"C:\Users\demo\AppData\Local\Temp\x.exe",
        )]),
        run: Some(vec![(
            "Run\\x".to_owned(),
            r"C:\Users\demo\Downloads\x.exe".to_owned(),
        )]),
        hosts: Some(Hosts {
            size: 10,
            mtime_ms: 1,
            lines: vec!["127.0.0.1 a".to_owned()],
        }),
        proxy: Some((String::new(), String::new(), 0)),
    };
    assert!(diff(&mut base, reading.clone(), &Places::demo()).is_empty());
    assert!(
        base.startup.is_some()
            && base.run.is_some()
            && base.hosts.is_some()
            && base.proxy.is_some()
    );
    assert!(
        diff(&mut base, reading, &Places::demo()).is_empty(),
        "unchanged"
    );
}

#[test]
fn an_unreadable_part_keeps_its_baseline() {
    let mut base = Baselines::default();
    let first = Reading {
        hosts: Some(Hosts {
            size: 10,
            mtime_ms: 1,
            lines: Vec::new(),
        }),
        ..Reading::default()
    };
    diff(&mut base, first, &Places::demo());
    assert!(diff(&mut base, Reading::default(), &Places::demo()).is_empty());
    assert_eq!(base.hosts, Some((10, 1)));
}

#[test]
fn sweeploom_own_startup_entry_is_never_a_finding() {
    let mut base = Baselines::default();
    let places = Places::demo();
    diff(
        &mut base,
        Reading {
            startup: Some(Vec::new()),
            ..Reading::default()
        },
        &places,
    );
    let own = Reading {
        startup: Some(vec![entry(
            "SweepLoom.cmd",
            2,
            r"C:\Users\demo\AppData\Local\SweepLoom\sweeploom-gui.exe",
        )]),
        ..Reading::default()
    };
    assert!(diff(&mut base, own, &places).is_empty());
}

#[test]
fn proxy_changes_need_a_new_value_or_the_switch_turned_on() {
    let mut base = Baselines::default();
    let places = Places::demo();
    let proxy = |server: &str, pac: &str, on: u32| Reading {
        proxy: Some((server.to_owned(), pac.to_owned(), on)),
        ..Reading::default()
    };
    diff(&mut base, proxy("", "http://corp/pac", 0), &places);
    assert!(diff(&mut base, proxy("", "http://corp/pac", 0), &places).is_empty());
    // Clearing a value is not a finding.
    assert!(diff(&mut base, proxy("", "", 0), &places).is_empty());
    let found = diff(&mut base, proxy("127.0.0.1:8080", "", 1), &places);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].rule, "net.proxy");
}
