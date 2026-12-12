use super::*;

fn check(
    name: &str,
    class: ProcessSafetyClass,
    services: &[&str],
    pid: u32,
) -> Result<(), Refusal> {
    let services: Vec<String> = services.iter().map(|s| (*s).to_owned()).collect();
    stop_check(name, class, &services, pid, 999, StopAccess::Allowed)
}

#[test]
fn an_ordinary_process_of_the_user_may_be_stopped() {
    assert_eq!(
        check("node.exe", ProcessSafetyClass::DevServer, &[], 4242),
        Ok(())
    );
    assert_eq!(
        check("python", ProcessSafetyClass::Unknown, &[], 77),
        Ok(())
    );
}

#[test]
fn system_classes_and_protected_names_are_refused() {
    for class in [
        ProcessSafetyClass::SystemCritical,
        ProcessSafetyClass::SystemService,
    ] {
        assert_eq!(check("x.exe", class, &[], 500), Err(Refusal::System));
    }
    for name in [
        "lsass.exe",
        "LSASS.EXE",
        "System",
        "launchd",
        "services.exe",
    ] {
        assert_eq!(
            check(name, ProcessSafetyClass::UserApp, &[], 500),
            Err(Refusal::System),
            "{name}"
        );
    }
    assert_eq!(
        check("x", ProcessSafetyClass::UserApp, &[], 4),
        Err(Refusal::System)
    );
}

#[test]
fn svchost_is_refused_with_the_service_count() {
    let refusal = check(
        "svchost.exe",
        ProcessSafetyClass::SystemService,
        &["Dnscache", "Dhcp"],
        900,
    );
    assert_eq!(refusal, Err(Refusal::SharedHost(2)));
    assert!(refusal.unwrap_err().text().contains("2 services"));
    // Even when the service list could not be read, the name alone refuses it.
    assert_eq!(
        check("svchost.exe", ProcessSafetyClass::UserApp, &[], 900),
        Err(Refusal::System)
    );
}

#[test]
fn sweeploom_does_not_offer_to_stop_itself() {
    let own = stop_check(
        "sweeploom-gui.exe",
        ProcessSafetyClass::UserApp,
        &[],
        999,
        999,
        StopAccess::Allowed,
    );
    assert_eq!(own, Err(Refusal::Itself));
}

#[test]
fn the_os_has_the_last_word() {
    for access in [StopAccess::Denied, StopAccess::Unknown] {
        let result = stop_check(
            "node.exe",
            ProcessSafetyClass::DevServer,
            &[],
            4242,
            999,
            access,
        );
        assert_eq!(result, Err(Refusal::NeedsRights));
    }
    assert!(Refusal::NeedsRights.text().contains("administrator"));
}

#[test]
fn the_stub_is_never_ready_and_every_elevated_call_says_why() {
    let helper = NoHelper;
    assert!(!helper.ready());
    let target = Target {
        proto: NetProto::Tcp,
        port: 80,
        exe: None,
        services: Vec::new(),
    };
    assert_eq!(helper.block_port(&target), Err(HELPER_TIP.to_owned()));
    assert!(helper.stop_service("Spooler").is_err());
    assert!(helper.disable_service("Spooler").is_err());
    assert_eq!(
        HELPER_TIP,
        "Needs the elevated helper, arrives with the Disks build"
    );
}

#[test]
fn a_stale_key_is_not_stopped() {
    // No such process: the backend refuses and the message says why.
    let key = ProcessKey::new(u32::MAX - 7, Some(std::time::UNIX_EPOCH));
    assert!(stop(key).is_err());
}
