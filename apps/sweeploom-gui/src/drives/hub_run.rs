//! The guard thread's loop: wait for the next message or timer, feed the guard, publish what it says.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use sweeploom_devices::DeviceEvent;

use super::guard::{Guard, Out};
use super::hub::{Msg, Repaint, Shared, held};

pub(super) fn run(mut guard: Guard, rx: &Receiver<Msg>, shared: &Mutex<Shared>, repaint: &Repaint) {
    let mut subs: Vec<Sender<DeviceEvent>> = Vec::new();
    publish(&mut guard, shared, repaint, &mut subs);
    loop {
        let now = Instant::now();
        let got = match guard.next_deadline(now) {
            Some(at) => rx.recv_timeout(
                at.saturating_duration_since(now)
                    .max(Duration::from_millis(1)),
            ),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let now = Instant::now();
        match got {
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Msg::Subscribe(tx)) => subs.push(tx),
            Ok(Msg::Event(event)) => guard.event(event, now),
            Ok(Msg::Config(cfg)) => guard.configure(cfg, now),
            Ok(Msg::SyncNow(id)) => guard.sync_now(id.as_ref(), now),
            Ok(Msg::Run(id, status)) => guard.run_status(&id, status, now),
            Ok(Msg::Busy(guid, on)) => guard.set_busy(&guid, on, now),
            Ok(Msg::Confirm(id)) => guard.confirm(&id, now),
            Ok(Msg::Decline(id)) => guard.decline(&id, now),
            Err(RecvTimeoutError::Timeout) => {}
        }
        guard.timer(now);
        publish(&mut guard, shared, repaint, &mut subs);
    }
}

fn publish(
    guard: &mut Guard,
    shared: &Mutex<Shared>,
    repaint: &Repaint,
    subs: &mut Vec<Sender<DeviceEvent>>,
) {
    let outs = guard.drain();
    let (rows, details) = guard.snapshot();
    let mut wake = false;
    let mut state = held(shared);
    if state.rows != rows || state.details != details {
        (state.rows, state.details) = (rows, details);
        wake = true;
    }
    (state.settings, state.session_locked) = (Some(guard.cfg.settings), guard.session_locked);
    let listening = !subs.is_empty();
    for out in outs {
        wake |= match out {
            Out::Log(_) => false,
            Out::Event(_) => listening,
            _ => true,
        };
        match out {
            Out::Vault(signal) => state.vault.push(signal),
            Out::Notice(text) => state.notices.push(text),
            Out::Log(line) => state.logs.push(line),
            Out::Run(request) => state.runs.push(request),
            Out::Strip(id, guid) => state.strips.push((id, guid)),
            Out::Adopt(id, serial) => state.adopted.push((id, serial)),
            Out::Event(event) => subs.retain(|tx| tx.send(event.clone()).is_ok()),
            Out::Changed => {}
        }
    }
    drop(state);
    if wake {
        repaint();
    }
}
