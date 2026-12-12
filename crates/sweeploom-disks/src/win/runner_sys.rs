//! The runner thread on Windows: launch, connect, verify, relay.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, select, unbounded};

use super::{Ending, fill, lost, relay};
use crate::model_plan::{OpEvent, OpRequest, Phase};
use crate::protocol;
use crate::win::elevate::{self, Helper, Launch};
use crate::win::pipe::{Pipe, current_sid};
use crate::{DiskError, OpHandle};

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub(super) fn start(request: OpRequest) -> Result<OpHandle, DiskError> {
    let request = fill(request, current_sid()?, std::process::id(), now_ms());
    protocol::validate(&request).map_err(|_| DiskError::Unsupported("the request is not valid"))?;
    let argument = protocol::encode_request(&request)?;
    let (tx, events) = unbounded();
    let (cancel, cancelled) = unbounded();
    std::thread::Builder::new()
        .name("disk-op-runner".into())
        .spawn(move || run(&request, &argument, &tx, &cancelled))
        .map_err(|e| DiskError::Io(e.to_string()))?;
    Ok(OpHandle { events, cancel })
}

fn run(request: &OpRequest, argument: &str, tx: &Sender<OpEvent>, cancelled: &Receiver<()>) {
    let _ = tx.send(OpEvent::Phase(Phase::Permission));
    let helper = match elevate::launch(argument) {
        Ok(helper) => helper,
        Err(Launch::Declined) => {
            let _ = tx.send(OpEvent::Declined);
            return;
        }
        Err(Launch::Failed(error)) => {
            let _ = tx.send(OpEvent::Lost(error.to_string()));
            return;
        }
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    let alive = || helper.exit_code().is_none();
    let pipe = match Pipe::connect(&request.pipe, deadline, &alive) {
        Ok(pipe) => Arc::new(pipe),
        Err(_) => {
            let _ = tx.send(OpEvent::Lost(gone(&helper)));
            return;
        }
    };
    if pipe.server_pid() != Some(helper.pid) {
        let _ = tx.send(OpEvent::Lost("pipe owner mismatch".to_owned()));
        return;
    }
    if pipe.write_line(&protocol::go_line(&request.id)).is_err() {
        let _ = tx.send(OpEvent::Lost(gone(&helper)));
        return;
    }
    let (stop, stopped) = bounded::<()>(0);
    let forward = Arc::clone(&pipe);
    let cancelled = cancelled.clone();
    std::thread::spawn(move || {
        select! {
            recv(cancelled) -> message => {
                if message.is_ok() {
                    let _ = forward.write_line(&protocol::cancel_line());
                }
            }
            recv(stopped) -> _ => {}
        }
    });
    let mut read = |buffer: &mut [u8]| pipe.read(buffer);
    let ending = relay(&mut read, tx);
    drop(stop);
    let code = match ending {
        Ending::Finished => None,
        _ => helper.wait(5_000),
    };
    if let Some(event) = lost(&ending, code) {
        let _ = tx.send(event);
    }
}

fn gone(helper: &Helper) -> String {
    helper.wait(2_000).map_or_else(
        || "The helper did not answer. Nothing was done.".to_owned(),
        protocol::exit_text,
    )
}
