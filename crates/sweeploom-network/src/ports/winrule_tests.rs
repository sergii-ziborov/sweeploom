use super::*;

fn env(name: &str) -> Option<String> {
    match name.to_ascii_lowercase().as_str() {
        "systemroot" => Some(r"C:\Windows".to_owned()),
        "programfiles" => Some(r"C:\Program Files".to_owned()),
        _ => None,
    }
}

fn rule(text: &str) -> WinRule {
    parse_rule(text, &env).expect("a valid rule")
}


#[test]
fn a_rule_text_is_read_field_by_field() {
    let parsed = rule(
        r"v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=17|LPort=5353|App=%SystemRoot%\system32\svchost.exe|Svc=Dnscache|Name=@%SystemRoot%\system32\firewallapi.dll,-37302|Profile=Private|Profile=Public|RA4=LocalSubnet|",
    );
    assert!(parsed.allow && parsed.inbound && parsed.active);
    assert_eq!(parsed.proto, Some(17));
    assert_eq!(parsed.ports, vec![(5353, 5353)]);
    assert!(!parsed.any_port);
    assert_eq!(
        parsed.app.as_deref(),
        Some(r"c:\windows\system32\svchost.exe")
    );
    assert_eq!(parsed.service.as_deref(), Some("dnscache"));
    assert_eq!(parsed.profiles, PRIVATE | PUBLIC);
    assert_eq!(parsed.remote, Remote::Local);
}

#[test]
fn port_lists_ranges_and_keywords() {
    let parsed = rule("v2.31|Action=Block|Active=TRUE|Dir=In|LPort=80,8000-8010,RPC|");
    assert_eq!(parsed.ports, vec![(80, 80), (8000, 8010)]);
    let keyword = rule("v2.31|Action=Allow|Active=TRUE|Dir=In|LPort=RPC-EPMap|");
    assert!(!keyword.any_port && keyword.ports.is_empty());
    let none = rule("v2.31|Action=Allow|Active=TRUE|Dir=In|");
    assert!(none.any_port);
}

#[test]
fn malformed_text_and_other_actions_are_dropped() {
    assert!(parse_rule("", &env).is_none());
    assert!(parse_rule("garbage with no fields", &env).is_none());
    assert!(parse_rule("v2.31|Action=Bypass|Active=TRUE|Dir=In|", &env).is_none());
}

#[test]
fn remote_scopes() {
    let remote =
        |ra: &str| rule(&format!("v2.31|Action=Allow|Active=TRUE|Dir=In|RA4={ra}|")).remote;
    assert_eq!(remote("LocalSubnet"), Remote::Local);
    assert_eq!(remote("192.168.1.0/255.255.255.0"), Remote::Local);
    assert_eq!(remote("10.0.0.1-10.0.0.9"), Remote::Local);
    assert_eq!(remote("8.8.8.8"), Remote::Custom);
    assert_eq!(remote("LocalSubnet,8.8.8.8"), Remote::Custom);
    assert_eq!(remote("Any"), Remote::Any);
    assert_eq!(
        rule("v2.31|Action=Allow|Active=TRUE|Dir=In|").remote,
        Remote::Any
    );
}

#[test]
fn environment_variables_expand_and_unknown_ones_stay() {
    assert_eq!(expand(r"%SystemRoot%\a", &env), r"C:\Windows\a");
    assert_eq!(expand(r"%nope%\a", &env), r"%nope%\a");
    assert_eq!(expand("100% sure", &env), "100% sure");
    assert_eq!(expand("%", &env), "%");
}
