use std::path::Path;

use super::tests::{NODE, ON, policy, rule, system, tcp};
use super::*;

#[test]
fn a_block_rule_decides_only_for_the_profiles_it_covers() {
    // What the first-run prompt writes when only "Private networks" is ticked:
    // an allow rule for Private and a block rule for Public.
    let policy = policy(&[
        r"v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|Profile=Private|App=C:\Program Files\nodejs\node.exe|Name=Node allow|",
        r"v2.31|Action=Block|Active=TRUE|Dir=In|Protocol=6|Profile=Public|App=C:\Program Files\nodejs\node.exe|Name=Node block|",
    ]);
    let node = Path::new(r"C:\Program Files\nodejs\node.exe");
    assert_eq!(
        policy.verdict(&tcp(3000, Some(node), &[])),
        FirewallVerdict::Allowed {
            rule: "Node allow".to_owned(),
            subnet_only: false
        }
    );
}

#[test]
fn blocked_needs_a_block_rule_on_every_enabled_profile() {
    let block = |profile: &str| {
        format!("v2.31|Action=Block|Active=TRUE|Dir=In|Protocol=6|LPort=80|{profile}|Name=No web|")
    };
    let all = policy(&[&block("Profile=Domain|Profile=Private|Profile=Public")]);
    assert!(matches!(
        all.verdict(&tcp(80, None, &[])),
        FirewallVerdict::Blocked { .. }
    ));
    let everywhere = policy(&[&block("Active=TRUE")]);
    assert!(matches!(
        everywhere.verdict(&tcp(80, None, &[])),
        FirewallVerdict::Blocked { .. }
    ));
    // Public only, with inbound allowed by default elsewhere: still open.
    let open = Profile {
        enabled: true,
        block_inbound: false,
    };
    let public = WinPolicy::new(vec![rule(&block("Profile=Public"))], [open, open, ON]);
    assert_eq!(
        public.verdict(&tcp(80, None, &[])),
        FirewallVerdict::DefaultAllow
    );
}

#[test]
fn a_system_rule_matches_the_kernel_listener_and_nothing_else() {
    let smb = policy(&[
        "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=445|App=System|RA4=LocalSubnet|Name=File and Printer Sharing (SMB-In)|",
    ]);
    assert_eq!(
        smb.verdict(&system(445)),
        FirewallVerdict::Allowed {
            rule: "File and Printer Sharing (SMB-In)".to_owned(),
            subnet_only: true
        }
    );
    // The same rule says nothing about other programs.
    let other = Path::new(r"C:\tools\other.exe");
    assert_eq!(
        smb.verdict(&tcp(445, Some(other), &[])),
        FirewallVerdict::NoAllowRule
    );
    // And a rule for a program path never covers the kernel.
    assert_eq!(
        policy(&[NODE]).verdict(&system(3000)),
        FirewallVerdict::NoAllowRule
    );
}

#[test]
fn an_unreadable_program_is_unknown_unless_a_rule_without_a_program_decides() {
    let by_program = policy(&[NODE]);
    let verdict = by_program.verdict(&tcp(3000, None, &[]));
    assert!(
        matches!(verdict, FirewallVerdict::Unknown(_)),
        "{verdict:?}"
    );
    // A program rule for another port cannot cover it, so the default stands.
    let elsewhere = policy(&[
        r"v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=81|App=C:\a.exe|Name=A|",
    ]);
    assert_eq!(
        elsewhere.verdict(&tcp(80, None, &[])),
        FirewallVerdict::NoAllowRule
    );
    let by_port = policy(&[
        NODE,
        "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=3000|Name=Dev|",
    ]);
    assert!(matches!(
        by_port.verdict(&tcp(3000, None, &[])),
        FirewallVerdict::Allowed { .. }
    ));
}
