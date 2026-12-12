//! Networks this computer joined: how often, with what security, through which access points.
//! Access points are kept only as salted hashes, so the file is not a readable list of addresses.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use sweeploom_watchos::wifi::{Mac, Pmf, Security};

use super::facts::{pmf_of, pmf_word, security_of, security_word};

/// Networks kept.
pub(crate) const MAX_NETS: usize = 64;
/// Access points kept per network.
pub(crate) const MAX_BSSIDS: usize = 64;

/// One network.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Net {
    /// The name as text.
    pub label: String,
    /// Joins seen.
    pub joins: u32,
    /// Last known security.
    pub sec: String,
    /// Last known frame protection.
    pub pmf: String,
    /// Salted hashes of the access points used.
    pub bssids: Vec<String>,
    /// Every known access point has a manufacturer address.
    pub global_only: bool,
    /// The "no frame protection" note was raised.
    pub noted_pmf: bool,
    /// Last join, unix ms (the cap drops the oldest).
    pub last_ms: u64,
}

/// Every network.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Nets {
    /// Salt of the access point hashes.
    pub salt: String,
    /// By hashed name.
    pub nets: BTreeMap<String, Net>,
}

/// What one join says about the network.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Join {
    /// The security got weaker than the last known: `(before, after)`.
    pub weaker: Option<(Security, Security)>,
    /// PMF went from Required to Off.
    pub pmf_lost: bool,
    /// An access point never seen for this network, which has >= 3 joins and a known one.
    pub new_bssid: bool,
    /// The new access point is locally administered and all known ones are not.
    pub local_twin: bool,
    /// Joins so far, this one included.
    pub joins: u32,
    /// PMF is Off and the note was not raised yet.
    pub note_pmf: bool,
}

/// FNV-1a 64 as hex.
pub(crate) fn fnv_hex(parts: &[&[u8]]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.iter().chain(&[0xff]) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// Key of a network name.
pub(crate) fn net_key(ssid: &[u8]) -> String {
    fnv_hex(&[ssid])
}

fn new_salt() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let here = &nanos as *const u128 as usize;
    fnv_hex(&[
        &nanos.to_le_bytes(),
        &std::process::id().to_le_bytes(),
        &here.to_le_bytes(),
    ])
}

impl Nets {
    fn hash(&mut self, mac: Mac) -> String {
        if self.salt.is_empty() {
            self.salt = new_salt();
        }
        fnv_hex(&[self.salt.as_bytes(), &mac.0])
    }

    /// Record a join and say how it compares with what was known.
    pub(crate) fn join(
        &mut self,
        ssid: &[u8],
        bssid: Option<Mac>,
        security: Security,
        pmf: Pmf,
        now_ms: u64,
    ) -> Join {
        let hashed = bssid.map(|mac| self.hash(mac));
        let net = self.nets.entry(net_key(ssid)).or_default();
        net.label = String::from_utf8_lossy(ssid).chars().take(32).collect();
        let before_sec = (!net.sec.is_empty()).then(|| security_of(&net.sec));
        let before_pmf = pmf_of(&net.pmf);
        let mut join = Join::default();
        let weaker = |before: Security| {
            security != Security::Unknown
                && before != Security::Unknown
                && (security < before || (security == Security::Open && before != Security::Open))
        };
        if let Some(before) = before_sec.filter(|b| weaker(*b)) {
            join.weaker = Some((before, security));
        }
        join.pmf_lost = before_pmf == Pmf::Required && pmf == Pmf::Off;
        if let (Some(hash), Some(mac)) = (&hashed, bssid) {
            let known = net.bssids.contains(hash);
            join.new_bssid = !known && net.joins >= 3 && !net.bssids.is_empty();
            join.local_twin = join.new_bssid && mac.locally_administered() && net.global_only;
            if !known {
                if net.bssids.is_empty() {
                    net.global_only = true;
                }
                net.global_only &= !mac.locally_administered();
                net.bssids.push(hash.clone());
                if net.bssids.len() > MAX_BSSIDS {
                    net.bssids.remove(0);
                }
            }
        }
        net.joins = net.joins.saturating_add(1);
        join.joins = net.joins;
        if security != Security::Unknown {
            net.sec = security_word(security).to_owned();
        }
        if pmf != Pmf::Unknown {
            net.pmf = pmf_word(pmf).to_owned();
        }
        net.last_ms = now_ms;
        join.note_pmf = pmf == Pmf::Off && !net.noted_pmf;
        join
    }

    /// The last join was the same link, refined (Windows reports a link up to three times).
    pub(crate) fn unjoin(&mut self, ssid: &[u8]) {
        if let Some(net) = self.nets.get_mut(&net_key(ssid)) {
            net.joins = net.joins.saturating_sub(1);
        }
    }

    /// The note for this network was raised.
    pub(crate) fn noted(&mut self, ssid: &[u8]) {
        if let Some(net) = self.nets.get_mut(&net_key(ssid)) {
            net.noted_pmf = true;
        }
    }

    /// Last known security and PMF of a network.
    #[cfg(test)]
    pub(crate) fn known(&self, ssid: &[u8]) -> Option<(Security, Pmf)> {
        let net = self.nets.get(&net_key(ssid))?;
        Some((security_of(&net.sec), pmf_of(&net.pmf)))
    }

    /// Keep [`MAX_NETS`] networks, the most recently joined.
    pub(crate) fn cap(&mut self) {
        while self.nets.len() > MAX_NETS {
            let oldest = (self.nets.iter())
                .min_by_key(|(_, net)| net.last_ms)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => self.nets.remove(&key),
                None => break,
            };
        }
    }
}

/// The networks of the running app: the OS listener's judge and the store share them.
pub(crate) fn shared() -> &'static Mutex<Nets> {
    static NETS: OnceLock<Mutex<Nets>> = OnceLock::new();
    NETS.get_or_init(|| Mutex::new(Nets::default()))
}

#[cfg(test)]
#[path = "tests_nets.rs"]
mod tests;
