//! Roles of Firefox child processes. They start as
//! `firefox -contentproc ... -appDir <dir> <ppid> "<id>" <type>`.

use super::{Role, RoleKind};

/// Role from the process type, the last argument of a `-contentproc` line.
pub(super) fn role(args: &[String]) -> Option<Role> {
    let kind = args.last()?.trim_matches('"');
    let found = match kind {
        "tab" | "webIsolated" | "web" | "webLargeAllocation" => Role::new(RoleKind::Tab, true),
        "gpu" => Role::new(RoleKind::Gpu, true),
        "rdd" => Role::named(RoleKind::Video, true, "media decoder"),
        "socket" => Role::new(RoleKind::Network, true),
        "utility" => Role::new(RoleKind::Utility, true),
        "forkserver" => Role::new(RoleKind::Zygote, true),
        "gmplugin" => Role::named(RoleKind::Plugin, true, "media plugin"),
        "extension" => Role::new(RoleKind::Extension, true),
        "privilegedabout" => Role {
            site: Some("about: pages".to_owned()),
            ..Role::new(RoleKind::Tab, true)
        },
        "inference" => Role::named(RoleKind::Utility, true, "inference"),
        other => Role::named(RoleKind::Utility, true, other),
    };
    Some(found)
}
