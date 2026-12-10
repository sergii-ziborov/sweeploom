//! Catalog entries of Watch 2 (rules 27 to 31). Initial text from the spec; package W2 owns the final
//! wording. Titles say only what was observed; details name an attack only as possible or likely.

use super::{Needs, Rule};
use crate::watch::types::Family;

/// `app.spike`: an app's activity jumped far above its usual.
pub(super) const APP_SPIKE: Rule = Rule {
    id: "app.spike",
    family: Family::Apps,
    title: "An app's activity jumped far above its usual",
    why: "Backups, ransomware, data theft and runaway loops all start as a sudden rise in CPU, disk, network, new connections or new child processes. Comparing an app with its own history at the same time of day finds it without a list of bad names.",
    false_pos: "Builds, updates, game launches, backups and virus scans spike on purpose. Programs that only just started are not judged, and apps that behave like this every day teach SweepLoom their normal.",
    data: "Process samples",
    needs: Needs::FULL,
};

/// `app.trend`: an app's activity is climbing and may spike soon.
pub(super) const APP_TREND: Rule = Rule {
    id: "app.trend",
    family: Family::Apps,
    title: "An app's activity is climbing and may spike soon",
    why: "A steady climb over the last minutes often comes before the jump itself, so this warns a few minutes early while there is still time to look.",
    false_pos: "A download or a build that is simply getting going climbs the same way. The warning clears itself when the climb stops.",
    data: "Process samples",
    needs: Needs::FULL,
};

/// `app.usb_exec`: a program started from a removable drive.
pub(super) const APP_USB_EXEC: Rule = Rule {
    id: "app.usb_exec",
    family: Family::Apps,
    title: "A program started from a removable drive",
    why: "Malware often spreads on USB sticks and runs from them without installing. A script or program started right after the drive was plugged in is the usual shape.",
    false_pos: "Portable apps, installers and tools you carry on purpose. A signed portable app is Low, and the same file on the same stick is not reported twice.",
    data: "Processes",
    needs: Needs::FULL,
};

/// `file.usb_bulk`: a removable drive is read in bulk by an unexpected program.
pub(super) const FILE_USB_BULK: Rule = Rule {
    id: "file.usb_bulk",
    family: Family::Files,
    title: "A removable drive is being read in bulk by an unexpected program",
    why: "Copying everything off a stick, or off a drive you plug in for a moment, is how data is taken. File managers, backup tools and photo apps do the same on purpose, so they are left out.",
    false_pos: "Indexers, IDEs and sync tools reading a drive you use as a work disk. Those are Low when signed and installed normally.",
    data: "Open files, process I/O",
    needs: Needs::FULL,
};

/// `net.wifi_deauth`: the Wi-Fi link was ended in a way that can be forced.
pub(super) const NET_WIFI_DEAUTH: Rule = Rule {
    id: "net.wifi_deauth",
    family: Family::Network,
    title: "Wi-Fi was disconnected in a way that can be forced",
    why: "Anyone in radio range can send forged disconnect frames to push a computer off a network, often so that it joins a copy of the network with weaker security. Repeated drops, frames from the access point and a changed access point or security are the signs.",
    false_pos: "Router restarts, weak signal, roaming between your own access points, sleep and driver faults look the same on some systems.",
    data: "Wi-Fi link events",
    needs: Needs::FULL,
};
