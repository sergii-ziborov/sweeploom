//! Windows device notifications clear the buffer and suspend timeline recording.

use crossbeam_channel::Receiver;
use sweeploom_devices::DeviceEvent;
use sweeploom_rewind::ClearReason;

use super::clear;
use crate::app::SweepLoomApp;

#[derive(Default)]
pub(super) struct PowerState {
    events: Option<Receiver<DeviceEvent>>,
    locked: bool,
    asleep: bool,
}

impl PowerState {
    pub(super) fn blocked(&self) -> bool {
        self.locked || self.asleep
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Power {
    Locked,
    Unlocked,
    Suspend,
    Resume,
}

impl super::Rewind {
    /// True when an offered sample would reach the worker now. False before the
    /// first visible sample (the worker starts lazily), while the machine is
    /// locked, and for inert and fake timelines.
    pub(crate) fn can_record(&self) -> bool {
        self.handle.is_some() && !self.inert && !self.fake && !self.power.blocked()
    }
}
/// Share the Drive Sync watcher, including when SweepLoom is in the tray.
pub(crate) fn subscribe_power(app: &mut SweepLoomApp) {
    if cfg!(windows)
        && app.prefs.rewind.enabled
        && !app.rewind.is_inert()
        && app.rewind.power.events.is_none()
    {
        app.rewind.power.events = Some(app.drives.subscribe());
    }
}

pub(crate) fn poll_power(app: &mut SweepLoomApp) {
    let Some(events) = app.rewind.power.events.clone() else {
        return;
    };
    for event in events.try_iter() {
        let power = match event {
            DeviceEvent::SessionLocked => Power::Locked,
            DeviceEvent::SessionUnlocked => Power::Unlocked,
            DeviceEvent::Suspend => Power::Suspend,
            DeviceEvent::Resume => Power::Resume,
            _ => continue,
        };
        on_power(app, power);
    }
}

/// Invalidate in-flight samples and stop recording until the OS allows it again.
pub(crate) fn on_power(app: &mut SweepLoomApp, event: Power) {
    match event {
        Power::Locked => {
            app.rewind.power.locked = true;
            clear(app, ClearReason::OsLock);
        }
        Power::Suspend => {
            app.rewind.power.asleep = true;
            clear(app, ClearReason::Sleep);
        }
        Power::Unlocked => app.rewind.power.locked = false,
        Power::Resume => app.rewind.power.asleep = false,
    }
    app.rewind.beat.reset();
    app.rewind.feed.last_alert = std::time::SystemTime::now();
}
