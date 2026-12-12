//! Debug builds: a made-up timeline stands in for live samples, for tests and shots.

use sweeploom_rewind::{Config, Control, FakeTimeline, Handle, Snap};

use super::Rewind;
use crate::app::SweepLoomApp;
use crate::netview::FlowReplay;

/// Record `fake` through an inline worker, show its newest frame as the live
/// state, and drop real samples from now on. Seeking then shows the story.
pub(crate) fn inject_fake(app: &mut SweepLoomApp, fake: &FakeTimeline) {
    let window = fake.samples.len().max(1) as u64 * 5;
    let config = Config {
        cap_bytes: 64 << 20,
        ..Config::new(window.max(600), 64)
    };
    let mut handle = Handle::inline(config, FlowReplay::default());
    fake.feed(&mut handle);
    handle.send(Control::Materialize {
        seq: 0,
        at: fake.now,
        snap: Snap::AtOrBefore,
    });
    handle.pump();
    if let Some(newest) = handle.poll() {
        app.snapshot = Some(newest.snapshot);
        app.sessions = newest.sessions;
        app.net.flows = newest.net;
    }
    app.rewind = Rewind::fake(handle);
}
