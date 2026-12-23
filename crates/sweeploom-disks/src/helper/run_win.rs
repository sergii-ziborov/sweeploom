//! The helper on Windows: the pipe handshake, the re-check, the mutex, then the run.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, unbounded};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

use super::analyze;
use super::decide::{Prepared, decide, exit_for};
use super::execute::{
    base_env, clone_progress, done_text, env_for, expected, failure_text_for, run_line, timeout_for,
};
use crate::model_ops::{Block, OpKind, RepairMode, Rule};
use crate::model_plan::{OpEvent, OpRequest, Phase};
use crate::protocol::{self, Control, exit};
use crate::win::pipe::{Lines, Pipe, image_of, same_image};
use crate::win::ps::{self, PsLine};
use crate::win::{bitmap, guard, health, host, ps_scripts, read};
use crate::{clusters, fingerprint};

const WAIT: Duration = Duration::from_secs(30);

/// The machine-wide mutex, released and closed on drop.
struct Mutex(HANDLE);

impl Mutex {
    fn take() -> Option<Self> {
        let name: Vec<u16> = super::MUTEX
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `name` is NUL-terminated; the handle is closed on drop.
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
            if handle.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return None;
            }
            Some(Self(handle))
        }
    }
}

impl Drop for Mutex {
    fn drop(&mut self) {
        // SAFETY: the handle is owned; closing the last handle releases the mutex.
        unsafe { CloseHandle(self.0) };
    }
}

/// Read control lines until EOF. Losing the GUI cancels only an operation that is safe to stop.
fn read_controls(
    read: &mut dyn FnMut(&mut [u8]) -> Result<usize, crate::DiskError>,
    cancel: &AtomicBool,
    cancel_on_eof: bool,
    on_control: &mut dyn FnMut(Control),
) {
    let mut lines = Lines::default();
    let mut buffer = vec![0u8; 4096];
    while let Ok(count @ 1..) = read(&mut buffer) {
        let Ok(complete) = lines.feed(&buffer[..count]) else {
            break;
        };
        for line in complete {
            match protocol::parse_control(&line) {
                Ok(Control::Cancel) => cancel.store(true, Ordering::Relaxed),
                Ok(control) => on_control(control),
                Err(_) => {}
            }
        }
    }
    if cancel_on_eof {
        cancel.store(true, Ordering::Relaxed);
    }
}

/// Read control lines in the background: the first goes to the channel, a `cancel` sets
/// the flag.
fn controls(pipe: Arc<Pipe>, cancel: Arc<AtomicBool>, cancel_on_eof: bool) -> Receiver<Control> {
    let (tx, rx) = unbounded();
    std::thread::spawn(move || {
        let mut read = |buffer: &mut [u8]| pipe.read(buffer);
        let mut on_control = |control| {
            let _ = tx.send(control);
        };
        read_controls(&mut read, &cancel, cancel_on_eof, &mut on_control);
    });
    rx
}

/// Serve `request`: the handshake, then the whole run. Returns the exit code.
pub(super) fn serve(request: &OpRequest) -> i32 {
    let Ok(pipe) = Pipe::serve(&request.pipe, &request.client_sid) else {
        return exit::PIPE;
    };
    let pipe = Arc::new(pipe);
    if !pipe.wait_client(WAIT).unwrap_or(false) || pipe.client_pid() != Some(request.client_pid) {
        return exit::PIPE;
    }
    let own = std::env::current_exe().ok();
    let client = image_of(request.client_pid);
    if !matches!((&own, &client), (Some(a), Some(b)) if same_image(a, b)) {
        return exit::PIPE;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let control = controls(
        Arc::clone(&pipe),
        Arc::clone(&cancel),
        crate::plan::cancellable(&request.op),
    );
    match control.recv_timeout(WAIT) {
        Ok(Control::Go(id)) if id == request.id => {}
        _ => return exit::PIPE,
    }
    let mut emit = |event: OpEvent| {
        let _ = pipe.write_line(&protocol::event_line(&event));
    };
    emit(OpEvent::Hello {
        pid: std::process::id(),
    });
    emit(OpEvent::Phase(Phase::Recheck));
    let prepared = match recheck(request) {
        Ok(prepared) => prepared,
        Err(block) => {
            let code = exit_for(&block);
            emit(OpEvent::Blocked(block));
            return code;
        }
    };
    let Some(_mutex) = Mutex::take() else {
        emit(OpEvent::Blocked(Block {
            rule: Rule::Busy,
            text: "Another disk operation is running. Try again when it ends.".to_owned(),
        }));
        return exit::BLOCKED;
    };
    let result = execute(&prepared, &mut emit, &cancel);
    let code = match &result {
        OpEvent::Done { ok: true, .. } => exit::OK,
        OpEvent::Blocked(block) => exit_for(block),
        _ => exit::FAILED,
    };
    emit(result);
    code
}

/// Read the layout again and decide on it. For Resize, Windows' exact bounds first.
pub(super) fn recheck(request: &OpRequest) -> Result<Prepared, Block> {
    let mut snapshot = read::snapshot().map_err(|error| Block {
        rule: Rule::LayoutChanged,
        text: format!("Could not read the disks again ({error}); nothing was done."),
    })?;
    if !host::for_client(&mut snapshot.host, &request.client_sid) {
        return Err(Block {
            rule: Rule::Unsupported,
            text: "Could not find the user folder of the account that asked; nothing was done."
                .to_owned(),
        });
    }
    let disk = crate::plan::find_disk(&snapshot.disks, &request.target.disk);
    let analysis = match (&request.op, disk) {
        (OpKind::Resize { .. }, Some(disk)) => {
            let env = base_env(disk, Some(request.target.extent));
            let mut found = None;
            let never = AtomicBool::new(false);
            let _ = ps::run(
                &ps_scripts::supported_script(),
                &env,
                Duration::from_secs(120),
                &never,
                &mut |line| {
                    if let PsLine::Event(value) = line {
                        found = Some(analyze::supported_only(disk, &request.fingerprint, &value));
                    }
                },
            );
            found
        }
        _ => None,
    };
    decide(request, &snapshot, now_ms(), analysis.as_ref())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Guards, the template and the Verify read. Returns `Done`, or `Blocked` when a guard
/// refused before anything ran.
pub(super) fn execute(
    prepared: &Prepared,
    emit: &mut dyn FnMut(OpEvent),
    cancel: &AtomicBool,
) -> OpEvent {
    let op = &prepared.request.op;
    let locks = matches!(
        op,
        OpKind::Format { .. }
            | OpKind::Delete
            | OpKind::Repair {
                mode: RepairMode::SpotFix
            }
    );
    if locks {
        emit(OpEvent::Phase(Phase::Lock));
    }
    if let Err(block) = guard::check(op, &prepared.disk, prepared.part.as_ref(), &prepared.disks) {
        return OpEvent::Blocked(block);
    }
    emit(OpEvent::Phase(Phase::Run));
    emit(OpEvent::Log(run_line(prepared)));
    let disk = &prepared.disk;
    let mut analysis = matches!(op, OpKind::Analyze)
        .then(|| analyze::empty(&disk.id, &prepared.request.fingerprint));
    let ran = ps::run(
        &ps_scripts::script_for(op),
        &env_for(prepared),
        timeout_for(op),
        cancel,
        &mut |line| match line {
            PsLine::Event(value)
                if value.get("kind").and_then(|k| k.as_str()) == Some("clone_progress") =>
            {
                if let Some(event) = clone_progress(&value) {
                    emit(event);
                }
            }
            PsLine::Event(value) => match analysis.as_mut() {
                Some(analysis) => analyze::apply(&value, disk, analysis),
                None => emit(OpEvent::Log(value.get("text").map_or_else(
                    || value.to_string(),
                    |t| t.as_str().unwrap_or_default().to_owned(),
                ))),
            },
            PsLine::Progress(pct, text) => emit(OpEvent::Progress { pct, text }),
            PsLine::Log(text) if !text.is_empty() => emit(OpEvent::Log(text)),
            PsLine::Log(_) => {}
        },
    );
    if let Some(analysis) = analysis.as_mut() {
        analysis.nvme = health::read(&disk.id).ok().and_then(|health| health.nvme);
        for volume in disk.partitions.iter().filter_map(|p| p.volume.as_ref()) {
            if let Ok(map) = bitmap::volume_bitmap(&volume.id, clusters::BINS) {
                analysis.bitmaps.push((volume.id.clone(), map));
            }
            if let Ok(dirty) = bitmap::is_dirty(&volume.id) {
                analysis.dirty.push((volume.id.clone(), dirty));
            }
        }
    }
    emit(OpEvent::Phase(Phase::Verify));
    let after = read::snapshot().ok();
    let verify_id = match op {
        OpKind::Clone {
            destination: Some(destination),
        } => destination,
        _ => &disk.id,
    };
    let after_disk = after
        .as_ref()
        .and_then(|s| crate::plan::find_disk(&s.disks, verify_id));
    let fingerprint_after = after_disk.map(fingerprint::of_disk);
    let (ok, text) = match ran.map(|()| expected(prepared, after_disk)) {
        Ok(Ok(())) => (true, done_text(prepared, after_disk)),
        Ok(Err(text)) => (false, text),
        Err(error) => (false, failure_text_for(op, &error)),
    };
    OpEvent::Done {
        ok,
        text,
        analysis: analysis.filter(|_| ok),
        fingerprint_after,
    }
}

#[cfg(test)]
mod disconnect_tests {
    use super::*;

    fn eof(cancel_on_eof: bool) -> bool {
        let cancel = AtomicBool::new(false);
        let mut read = |_buffer: &mut [u8]| Ok(0);
        read_controls(&mut read, &cancel, cancel_on_eof, &mut |_control| {});
        cancel.load(Ordering::Relaxed)
    }

    #[test]
    fn a_closed_control_channel_cancels_a_read_only_scan() {
        assert!(eof(true));
    }

    #[test]
    fn a_closed_control_channel_does_not_interrupt_a_non_cancellable_operation() {
        assert!(!eof(false));
    }
}
