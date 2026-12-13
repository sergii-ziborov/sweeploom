//! The body of one drive batch, on the "sweeploom-watch-drive" thread.

use std::path::PathBuf;
use std::time::SystemTime;

use sweeploom_watchos::drive::DriveKind;

use super::{Known, Probe, Reply};

/// The batch body (drive thread).
pub(super) fn run(
    probe: &dyn Probe,
    roots: &[(String, PathBuf)],
    sigs: &[(String, PathBuf)],
) -> Reply {
    let mut reply = Reply::default();
    for (canon, real) in roots {
        let own = probe.classify(real).ok();
        let kind = match probe.devices(real) {
            Ok(true) => DriveKind::Removable,
            _ => own.as_ref().map_or(DriveKind::Unknown, |facts| facts.kind),
        };
        let known = Known {
            kind,
            volume: own.as_ref().map(|facts| facts.volume.clone()),
            bus: own.as_ref().and_then(|facts| facts.bus),
            at: SystemTime::UNIX_EPOCH,
        };
        reply.roots.push((canon.clone(), known));
    }
    for (canon, real) in sigs {
        reply.sigs.push((canon.clone(), probe.signature(real)));
    }
    reply
}
