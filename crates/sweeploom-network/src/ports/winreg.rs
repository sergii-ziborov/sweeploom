//! Windows Firewall policy read from the registry, the store the firewall API
//! (`INetFwPolicy2`) itself serves rules from. Reading it needs no
//! administrator rights, no COM and no child process, and its values are not
//! translated, unlike the text of `netsh advfirewall`. Local rules come from
//! `FirewallPolicy\FirewallRules`, group policy rules from
//! `Policies\Microsoft\WindowsFirewall\FirewallRules`.

use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_DWORD, REG_SZ, RegCloseKey,
    RegEnumValueW, RegOpenKeyExW, RegQueryValueExW,
};

use super::Firewall;
use super::winpolicy::{Profile, WinPolicy};
use super::winrule::{WinRule, parse_rule};

const LOCAL: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
const POLICY: &str = r"SOFTWARE\Policies\Microsoft\WindowsFirewall";
/// Domain, private ("standard"), public.
const PROFILES: [&str; 3] = ["DomainProfile", "StandardProfile", "PublicProfile"];
/// The most values of one key read: a machine has hundreds, never this many.
const MAX_VALUES: u32 = 20_000;

/// An open registry key, closed on drop.
struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful RegOpenKeyExW and is closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open(path: &str) -> Option<Key> {
    let name = wide(path);
    let mut key: HKEY = ptr::null_mut();
    // SAFETY: `name` is NUL-terminated and `key` is a live out pointer.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            name.as_ptr(),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    (status == ERROR_SUCCESS).then_some(Key(key))
}

/// A `REG_DWORD` value of `key`.
fn dword(key: &Key, name: &str) -> Option<u32> {
    let name = wide(name);
    let (mut kind, mut value, mut size) = (0_u32, 0_u32, 4_u32);
    // SAFETY: `value` has room for the 4 bytes `size` announces.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            ptr::null(),
            &mut kind,
            ptr::from_mut(&mut value).cast(),
            &mut size,
        )
    };
    (status == ERROR_SUCCESS && kind == REG_DWORD).then_some(value)
}

/// The text of every `REG_SZ` value of `key`.
fn strings(key: &Key) -> Vec<String> {
    let mut out = Vec::new();
    // Rule names are short; a rule's text is a few hundred characters.
    let mut data = vec![0_u8; 8192];
    let mut index = 0;
    while index < MAX_VALUES {
        let mut name = vec![0_u16; 16_384];
        let (mut name_len, mut kind, mut data_len) = (name.len() as u32, 0_u32, data.len() as u32);
        // SAFETY: both buffers are writable for the lengths passed beside them.
        let status = unsafe {
            RegEnumValueW(
                key.0,
                index,
                name.as_mut_ptr(),
                &mut name_len,
                ptr::null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut data_len,
            )
        };
        if status == ERROR_MORE_DATA {
            // The call reports the size it needs; ask again for the same value.
            data.resize((data_len as usize).max(data.len() * 2), 0);
            continue;
        }
        if status != ERROR_SUCCESS {
            break;
        }
        index += 1;
        if kind == REG_SZ {
            let units: Vec<u16> = data[..data_len as usize]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|unit| *unit != 0)
                .collect();
            out.push(String::from_utf16_lossy(&units));
        }
    }
    out
}

fn rules_at(path: &str) -> Vec<WinRule> {
    let Some(key) = open(path) else {
        return Vec::new();
    };
    let env = |name: &str| std::env::var(name).ok();
    strings(&key)
        .iter()
        .filter_map(|text| parse_rule(text, &env))
        .collect()
}

/// A profile's switch and inbound default. Group policy overrides the local
/// setting; a missing value is the Windows default: on, inbound blocked.
fn profile(name: &str) -> Profile {
    let read = |value: &str| {
        let policy = open(&format!(r"{POLICY}\{name}")).and_then(|key| dword(&key, value));
        policy.or_else(|| open(&format!(r"{LOCAL}\{name}")).and_then(|key| dword(&key, value)))
    };
    Profile {
        enabled: read("EnableFirewall").is_none_or(|on| on != 0),
        // 1 blocks, 0 allows.
        block_inbound: read("DefaultInboundAction").is_none_or(|action| action != 0),
    }
}

/// Read the whole policy. `Unavailable` when the local rules key cannot be opened.
pub(crate) fn load() -> Firewall {
    if open(&format!(r"{LOCAL}\FirewallRules")).is_none() {
        return Firewall::Unavailable(
            "The Windows Firewall policy could not be opened for reading.".to_owned(),
        );
    }
    let mut rules = rules_at(&format!(r"{LOCAL}\FirewallRules"));
    rules.extend(rules_at(&format!(r"{POLICY}\FirewallRules")));
    Firewall::Windows(WinPolicy::new(rules, PROFILES.map(profile)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_store_is_readable_without_administrator_rights() {
        let Firewall::Windows(policy) = load() else {
            panic!("a Windows machine has a firewall policy store");
        };
        assert!(policy.rule_count() > 0, "the built-in rules are there");
    }

    #[test]
    fn profile_defaults_are_the_windows_defaults() {
        // A value that does not exist reads as absent, not as zero.
        let key = open(&format!(r"{LOCAL}\PublicProfile")).expect("the profile key exists");
        assert_eq!(dword(&key, "NoSuchValueEver"), None);
    }
}
