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

fn hosts(size: u64, lines: &[&str]) -> Reading {
    let lines = lines.iter().map(|line| (*line).to_owned()).collect();
    Reading {
        hosts: Some(Hosts {
            size,
            mtime_ms: size,
            lines,
        }),
        ..Reading::default()
    }
}

#[test]
fn docker_desktop_address_refreshes_are_not_hosts_changes() {
    let mut base = Baselines::default();
    let places = Places::demo();
    let old = ["127.0.0.1 localhost", "10.70.1.84 host.docker.internal"];
    diff(&mut base, hosts(5, &old), &places);
    let moved = [
        "127.0.0.1 localhost",
        "192.168.1.9 host.docker.internal gateway.docker.internal",
    ];
    assert!(diff(&mut base, hosts(6, &moved), &places).is_empty());
    let hijack = [moved[0], moved[1], "6.6.6.6 bank.example"];
    let found = diff(&mut base, hosts(7, &hijack), &places);
    assert_eq!(found.len(), 1);
    assert!(found[0].text.contains("bank.example") && !found[0].text.contains("docker"));
}

#[test]
fn secrets_never_reach_the_baseline() {
    let mut base = Baselines::default();
    let places = Places::demo();
    let reading = Reading {
        run: Some(vec![(
            r"Run\tool".to_owned(),
            r"C:\Program Files\T\tool.exe --api-key=SECRET123 https://x.test/a?token=ABC"
                .to_owned(),
        )]),
        proxy: Some((
            "http://user:hunter2@proxy.corp:8080".to_owned(),
            "https://pac.vendor.net/x.pac?key=SECRET456".to_owned(),
            1,
        )),
        ..Reading::default()
    };
    diff(&mut base, reading, &places);
    let stored = serde_json::to_string(&base).unwrap();
    for secret in ["SECRET123", "ABC", "hunter2", "SECRET456"] {
        assert!(!stored.contains(secret), "{secret} in {stored}");
    }
}

#[test]
fn a_pac_that_comes_back_is_not_a_new_value() {
    let mut base = Baselines::default();
    let places = Places::demo();
    let pac = |pac: &str| Reading {
        proxy: Some((String::new(), pac.to_owned(), 0)),
        ..Reading::default()
    };
    diff(&mut base, pac("http://corp/pac"), &places);
    assert!(diff(&mut base, pac(""), &places).is_empty());
    assert!(diff(&mut base, pac("http://corp/pac"), &places).is_empty());
    assert_eq!(diff(&mut base, pac("http://evil/pac"), &places).len(), 1);
}

#[test]
fn a_version_bump_in_a_run_entry_is_not_a_new_entry() {
    let mut base = Baselines::default();
    let places = Places::demo();
    let run = |version: &str| Reading {
        run: Some(vec![(
            format!(r"Run\GoogleUpdaterTaskUser{version}"),
            format!(r"C:\Users\demo\AppData\Local\Google\GoogleUpdater\{version}\updater.exe"),
        )]),
        ..Reading::default()
    };
    diff(&mut base, run("159.0.8140.0"), &places);
    assert!(diff(&mut base, run("160.0.1.0"), &places).is_empty());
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
