//! Windows Firewall rules as the policy store keeps them (the text the
//! firewall API serialises: `v2.31|Action=Allow|Dir=In|Protocol=6|LPort=80|...`)
//! and whether one rule covers one listening socket. Pure logic: the registry
//! reader that feeds it is Windows only, the parser is not.

use sweeploom_core::NetProto;

use super::Listener;
pub(crate) use super::winpath::{expand, normal};

/// Profile bits of [`WinRule::profiles`].
pub(crate) const DOMAIN: u8 = 1;
pub(crate) const PRIVATE: u8 = 2;
pub(crate) const PUBLIC: u8 = 4;

/// Who a rule admits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Remote {
    /// Any address.
    Any,
    /// The local subnet and similar on-link scopes only.
    Local,
    /// Named addresses or ranges that are not all local.
    Custom,
}

/// One firewall rule, reduced to what an inbound listener decision needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WinRule {
    pub name: String,
    pub allow: bool,
    pub inbound: bool,
    pub active: bool,
    /// IP protocol number; `None` for any.
    pub proto: Option<u16>,
    /// Local port ranges; meaningful only when `any_port` is false.
    pub ports: Vec<(u16, u16)>,
    pub any_port: bool,
    /// Program path, lower case with backslashes.
    pub app: Option<String>,
    /// Service short name, lower case; `*` for any service.
    pub service: Option<String>,
    pub remote: Remote,
    /// Profiles the rule applies to; 0 for all.
    pub profiles: u8,
}

fn ports_of(value: &str, rule: &mut WinRule) {
    rule.any_port = false;
    for token in value.split(',') {
        let token = token.trim();
        let range = match token.split_once('-') {
            Some((from, to)) => from.parse().ok().zip(to.parse().ok()),
            None => token.parse().ok().map(|port| (port, port)),
        };
        // Keywords such as RPC or IPHTTPSIn name no single port.
        rule.ports.extend(range);
    }
}

fn remote_of(tokens: &[&str]) -> Remote {
    if tokens.is_empty()
        || tokens
            .iter()
            .any(|t| t.eq_ignore_ascii_case("any") || *t == "*")
    {
        return Remote::Any;
    }
    let local = |token: &&str| {
        let lower = token.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "localsubnet" | "intranet" | "dns" | "dhcp" | "wins" | "defaultgateway"
        ) || local_range(&lower)
    };
    if tokens.iter().all(local) {
        Remote::Local
    } else {
        Remote::Custom
    }
}

/// An address or range inside a private block, such as `192.168.1.0/24`.
fn local_range(text: &str) -> bool {
    let start = text.split(['/', '-']).next().unwrap_or(text);
    start
        .parse::<std::net::IpAddr>()
        .is_ok_and(|ip| super::scope::scope_of(ip) == super::Scope::Lan)
}

/// Parse one rule value. `None` for a malformed or non allow/block rule.
pub(crate) fn parse_rule(text: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<WinRule> {
    let mut rule = WinRule {
        name: String::new(),
        allow: false,
        inbound: false,
        active: false,
        proto: None,
        ports: Vec::new(),
        any_port: true,
        app: None,
        service: None,
        remote: Remote::Any,
        profiles: 0,
    };
    let (mut action, mut remote) = (false, Vec::new());
    for part in text.split('|') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        match key {
            "Action" => {
                rule.allow = value.eq_ignore_ascii_case("allow");
                action = rule.allow || value.eq_ignore_ascii_case("block");
            }
            "Active" => rule.active = value.eq_ignore_ascii_case("true"),
            "Dir" => rule.inbound = value.eq_ignore_ascii_case("in"),
            "Protocol" => rule.proto = value.parse().ok().filter(|p| *p != 256),
            "App" => rule.app = Some(normal(&expand(value, env))),
            "Svc" => rule.service = Some(value.to_lowercase()),
            "Name" => value.clone_into(&mut rule.name),
            "Profile" => rule.profiles |= profile_bit(value),
            "RA4" | "RA6" => remote.extend(value.split(',').map(str::trim)),
            key if key.starts_with("LPort") => ports_of(value, &mut rule),
            _ => {}
        }
    }
    rule.remote = remote_of(&remote);
    action.then_some(rule)
}

fn profile_bit(name: &str) -> u8 {
    match name.to_ascii_lowercase().as_str() {
        "domain" => DOMAIN,
        "private" => PRIVATE,
        "public" => PUBLIC,
        _ => 0,
    }
}

impl WinRule {
    /// The name a person can read: resource references such as
    /// `@{Microsoft.Foo...}` or `@FirewallAPI.dll,-28502` become the program name.
    pub(super) fn shown(&self) -> String {
        if !self.name.is_empty() && !self.name.starts_with('@') {
            return self.name.clone();
        }
        let program = self
            .app
            .as_deref()
            .and_then(|app| app.rsplit('\\').next())
            .filter(|name| !name.is_empty());
        match program {
            Some(program) => format!("built-in rule for {program}"),
            None => "built-in rule".to_owned(),
        }
    }

    /// Does the rule cover `bit`, one profile? Inbound, active rules only.
    pub(super) fn applies(&self, bit: u8) -> bool {
        self.inbound && self.active && (self.profiles == 0 || self.profiles & bit != 0)
    }

    /// Whether the rule covers `listener`.
    pub(super) fn matches(&self, listener: &Listener) -> Match {
        let proto = match self.proto {
            None => true,
            Some(6) => listener.proto == NetProto::Tcp,
            Some(17) => listener.proto == NetProto::Udp,
            Some(_) => false,
        };
        let port = self.any_port
            || self
                .ports
                .iter()
                .any(|(from, to)| (*from..=*to).contains(&listener.port));
        let service = match self.service.as_deref() {
            None => true,
            Some("*") => !listener.services.is_empty(),
            Some(name) => listener
                .services
                .iter()
                .any(|hosted| hosted.eq_ignore_ascii_case(name)),
        };
        if !(proto && port && service) {
            return Match::No;
        }
        self.app
            .as_deref()
            .map_or(Match::Yes, |app| app_match(app, listener))
    }
}

/// Whether a rule covers a listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Match {
    Yes,
    No,
    /// Everything but the program fits, and the listener's program is not
    /// known, so the rule may or may not cover it.
    NeedsProgram,
}

/// The rule's program name for the kernel and `http.sys` listeners.
const SYSTEM: &str = "system";

/// The System process, pid 4: it owns the kernel and `http.sys` sockets, such
/// as file sharing and WinRM. Rules name it `App=System`, not by a path.
fn is_system(listener: &Listener) -> bool {
    listener.pid == 4 || listener.process.eq_ignore_ascii_case("system")
}

fn app_match(app: &str, listener: &Listener) -> Match {
    let system = is_system(listener);
    if app == SYSTEM || system {
        return if app == SYSTEM && system {
            Match::Yes
        } else {
            Match::No
        };
    }
    match listener.exe {
        Some(exe) if normal(&exe.to_string_lossy()) == app => Match::Yes,
        Some(_) => Match::No,
        None => Match::NeedsProgram,
    }
}
