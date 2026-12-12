//! One row of the Ports table: the listening sockets of one process on one
//! port and scope, with the firewall's verdict and the exposure guess. Pure
//! data in, rows out, so the logic is tested without a window.

use std::cmp::Ordering;
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::SystemTime;

use sweeploom_core::{NetProto, ProcessKey, ProcessSafetyClass};
use sweeploom_network::{
    Assessment, Exposure, Firewall, FirewallVerdict, Listener, Scope, assess, known_port_name,
    scope_of, service_label,
};

/// One listening socket with what the screen needs to know about its owner.
#[derive(Clone, Debug)]
pub(crate) struct Input {
    /// Owning process.
    pub owner: ProcessKey,
    /// Owner pid.
    pub pid: u32,
    /// Owner image name.
    pub process: String,
    /// Owner program image.
    pub exe: Option<PathBuf>,
    /// How SweepLoom classifies the owner.
    pub class: ProcessSafetyClass,
    /// Windows services the owner hosts (`svchost` only).
    pub services: Vec<String>,
    /// Transport protocol.
    pub proto: NetProto,
    /// Bind address.
    pub addr: IpAddr,
    /// Local port.
    pub port: u16,
    /// First sample that showed the socket.
    pub first_seen: SystemTime,
    /// Open before SweepLoom started watching.
    pub preexisting: bool,
    /// Peers connected to the socket now.
    pub connections: usize,
}

/// Identity of a row across frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RowId {
    pub owner: ProcessKey,
    pub proto: NetProto,
    pub port: u16,
    pub scope: Scope,
}

/// One port as the table shows it.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub id: RowId,
    pub pid: u32,
    pub process: String,
    /// The process as people name it: `svchost · Dnscache`.
    pub shown: String,
    pub exe: Option<PathBuf>,
    pub class: ProcessSafetyClass,
    pub services: Vec<String>,
    /// Bind addresses: `0.0.0.0` and `::` are one row.
    pub binds: Vec<IpAddr>,
    pub verdict: FirewallVerdict,
    pub assessment: Assessment,
    pub known: Option<&'static str>,
    pub first_seen: SystemTime,
    pub preexisting: bool,
    pub connections: usize,
}

impl Row {
    pub(crate) fn port(&self) -> u16 {
        self.id.port
    }

    pub(crate) fn proto(&self) -> NetProto {
        self.id.proto
    }

    pub(crate) fn scope(&self) -> Scope {
        self.id.scope
    }

    pub(crate) fn exposure(&self) -> Exposure {
        self.assessment.exposure
    }

    /// `TCP` or `UDP`.
    pub(crate) fn proto_label(&self) -> &'static str {
        proto_label(self.id.proto)
    }

    /// The bind addresses as one line.
    pub(crate) fn bind_text(&self) -> String {
        let list: Vec<String> = self.binds.iter().map(ToString::to_string).collect();
        list.join(" + ")
    }
}

pub(crate) fn proto_label(proto: NetProto) -> &'static str {
    if proto == NetProto::Tcp { "TCP" } else { "UDP" }
}

fn display(process: &str, services: &[String]) -> String {
    match service_label(services) {
        Some(label) => {
            let stem = process.strip_suffix(".exe").unwrap_or(process);
            format!("{stem} \u{00b7} {label}")
        }
        None => process.to_owned(),
    }
}

/// Group sockets of one process, protocol, port and scope (IPv4 and IPv6 of
/// the same service are one port), judge each group and sort the result.
pub(crate) fn build(inputs: &[Input], firewall: &Firewall) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for input in inputs {
        let id = RowId {
            owner: input.owner,
            proto: input.proto,
            port: input.port,
            scope: scope_of(input.addr),
        };
        if let Some(row) = rows.iter_mut().find(|row| row.id == id) {
            if !row.binds.contains(&input.addr) {
                row.binds.push(input.addr);
            }
            row.first_seen = row.first_seen.min(input.first_seen);
            row.preexisting &= input.preexisting;
            // Peers are counted per process and port, so each socket of the
            // group already carries the same number.
            row.connections = row.connections.max(input.connections);
        } else {
            rows.push(start(id, input));
        }
    }
    for row in &mut rows {
        judge(row, firewall);
    }
    sort(&mut rows, SortKey::default());
    rows
}

fn start(id: RowId, input: &Input) -> Row {
    Row {
        id,
        pid: input.pid,
        process: input.process.clone(),
        shown: display(&input.process, &input.services),
        exe: input.exe.clone(),
        class: input.class,
        services: input.services.clone(),
        binds: vec![input.addr],
        verdict: FirewallVerdict::Unknown(String::new()),
        assessment: Assessment {
            exposure: Exposure::LocalOnly,
            reasons: Vec::new(),
        },
        known: known_port_name(input.proto, input.port),
        first_seen: input.first_seen,
        preexisting: input.preexisting,
        connections: input.connections,
    }
}

fn judge(row: &mut Row, firewall: &Firewall) {
    let listener = Listener {
        proto: row.id.proto,
        port: row.id.port,
        pid: row.pid,
        process: &row.process,
        exe: row.exe.as_deref(),
        services: &row.services,
    };
    row.verdict = firewall.verdict(&listener);
    let ipv6 = row.binds.iter().any(IpAddr::is_ipv6);
    row.assessment = assess(row.id.scope, &row.verdict, row.id.proto, row.id.port, ipv6);
}

/// Table columns that sort.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Col {
    Port,
    Process,
    Scope,
    Firewall,
    Exposure,
    Service,
    First,
}

/// Column and direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SortKey {
    pub col: Col,
    pub desc: bool,
}

impl Default for SortKey {
    /// Most exposed first.
    fn default() -> Self {
        Self {
            col: Col::Exposure,
            desc: true,
        }
    }
}

fn scope_rank(scope: Scope) -> u8 {
    match scope {
        Scope::Localhost => 0,
        Scope::Lan => 1,
        Scope::Public => 2,
        Scope::AllInterfaces => 3,
    }
}

fn firewall_rank(verdict: &FirewallVerdict) -> u8 {
    match verdict {
        FirewallVerdict::Blocked { .. } | FirewallVerdict::NoAllowRule => 0,
        FirewallVerdict::Allowed {
            subnet_only: true, ..
        } => 1,
        FirewallVerdict::Allowed { .. } => 2,
        FirewallVerdict::PerApp { .. } => 3,
        FirewallVerdict::DefaultAllow | FirewallVerdict::Off => 4,
        FirewallVerdict::Unknown(_) => 5,
    }
}

fn compare(a: &Row, b: &Row, col: Col) -> Ordering {
    match col {
        Col::Port => a.port().cmp(&b.port()),
        Col::Process => a.shown.to_lowercase().cmp(&b.shown.to_lowercase()),
        Col::Scope => scope_rank(a.scope()).cmp(&scope_rank(b.scope())),
        Col::Firewall => firewall_rank(&a.verdict).cmp(&firewall_rank(&b.verdict)),
        Col::Exposure => a.exposure().cmp(&b.exposure()),
        Col::Service => a.known.unwrap_or("~").cmp(b.known.unwrap_or("~")),
        Col::First => a.first_seen.cmp(&b.first_seen),
    }
}

/// Order of two rows under `key`; ties fall back to port, protocol and
/// process so the table does not shuffle between samples.
pub(crate) fn order(a: &Row, b: &Row, key: SortKey) -> Ordering {
    let first = compare(a, b, key.col);
    let first = if key.desc { first.reverse() } else { first };
    first
        .then_with(|| a.port().cmp(&b.port()))
        .then_with(|| a.proto_label().cmp(b.proto_label()))
        .then_with(|| a.shown.cmp(&b.shown))
}

/// Sort `rows` by `key`.
pub(crate) fn sort(rows: &mut [Row], key: SortKey) {
    rows.sort_by(|a, b| order(a, b, key));
}

/// Which rows the table lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    /// Reachable from at least the local network.
    Reachable,
    /// Possibly reachable from the Internet.
    Internet,
}

impl Filter {
    pub(crate) fn keeps(self, row: &Row) -> bool {
        match self {
            Self::All => true,
            Self::Reachable => row.exposure() >= Exposure::Lan,
            Self::Internet => row.exposure() == Exposure::Internet,
        }
    }
}

/// Counts for the summary line: all, reachable beyond this computer, internet.
pub(crate) fn counts(rows: &[Row]) -> (usize, usize, usize) {
    let reachable = rows
        .iter()
        .filter(|row| Filter::Reachable.keeps(row))
        .count();
    let internet = rows
        .iter()
        .filter(|row| Filter::Internet.keeps(row))
        .count();
    (rows.len(), reachable, internet)
}

#[cfg(test)]
#[path = "row_tests.rs"]
mod tests;
