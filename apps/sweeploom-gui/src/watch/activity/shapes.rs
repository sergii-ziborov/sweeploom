//! Escalators and shapes (A.5 of the spec): counts in, steps and evidence lines out. Also the
//! `file.usb_bulk` judgement of one point (A.6).

use std::time::Duration;

use sweeploom_watchos::sign::Signature;

use super::super::allow::Identity;
use super::super::finding::Finding;
use super::super::memory::ms;
use super::super::places::{canon_str, under};
use super::super::procs::Proc;
use super::super::types::Severity;
use super::Metric;
use super::acc::{Closed, Rates, Row};
use super::files::{old, on_any};
use super::judge::{Brain, Ctx};
use super::series::value;

/// What the escalators look at for one app in one point.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ShapeIn<'a> {
    /// The metric that spiked.
    pub metric: Option<Metric>,
    /// All rates of the point.
    pub rates: Option<&'a Rates>,
    /// Most document files open for reading in one batch, last 10 min.
    pub docs_read: u16,
    /// Most document files open for writing in one batch, last 10 min.
    pub docs_write: u16,
    /// A `file.mass_write` alert is open for the app.
    pub mass_write: bool,
    /// The exe, cwd or script is on a removable volume: the drive text.
    pub removable: Option<&'a str>,
    /// `fresh`, or an unsigned or invalid signature.
    pub new_or_unsigned: bool,
    /// The app is Unverified: never escalated.
    pub unverified: bool,
}

/// What the escalators found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Esc {
    /// Steps up (ransom counts 2).
    pub steps: u8,
    /// A shape holds (learning apps need one, or `removable`).
    pub shaped: bool,
    /// A write shape: nudge the app into the hot set.
    pub ransom: bool,
    /// Evidence lines.
    pub lines: Vec<String>,
}

fn rate(rates: Option<&Rates>, metric: Metric) -> f32 {
    rates
        .map(|r| r[metric as usize])
        .filter(|x| x.is_finite())
        .unwrap_or(0.0)
}

/// The escalators of a spike of `input.metric`.
pub(super) fn escalate(input: &ShapeIn<'_>) -> Esc {
    let mut esc = Esc::default();
    let step = |esc: &mut Esc, by: u8, line: String, shape: bool| {
        esc.steps += by;
        esc.shaped |= shape;
        esc.lines.push(line);
    };
    if let Some(drive) = input.removable {
        step(
            &mut esc,
            1,
            format!("Runs from a removable drive ({drive})"),
            false,
        );
    }
    if input.new_or_unsigned {
        step(&mut esc, 1, "A new or unsigned program".to_owned(), false);
    }
    let (up, down) = (
        rate(input.rates, Metric::Up),
        rate(input.rates, Metric::Down),
    );
    match input.metric {
        Some(Metric::Up) if up >= 10.0 * down => {
            let line = format!("Upload shape: sends {up:.1} MB/s and receives only {down:.1} MB/s");
            step(&mut esc, 1, line, true);
        }
        Some(Metric::Conns) if input.docs_read >= 5 => {
            let n = input.docs_read;
            let line = format!(
                "Upload shape: new connections while {n} files under Documents were open for reading"
            );
            step(&mut esc, 1, line, true);
        }
        Some(Metric::Read) if input.docs_read >= 10 => {
            let n = input.docs_read;
            step(
                &mut esc,
                1,
                format!("{n} files under Documents open for reading"),
                true,
            );
        }
        Some(Metric::Write) if input.docs_write >= 5 || input.mass_write => {
            let line = if input.docs_write >= 5 {
                format!(
                    "{} files under Documents open for writing (ransomware shape)",
                    input.docs_write
                )
            } else {
                "See \"Many documents rewritten quickly\" for this app (ransomware shape)"
                    .to_owned()
            };
            step(&mut esc, 2, line, true);
            esc.ransom = true;
        }
        _ => {}
    }
    if input.unverified {
        esc.steps = 0;
        esc.lines
            .push("Not escalated: the exe is unreadable".to_owned());
    }
    esc
}

/// File managers that copy off a stick on the user's behalf.
const FILE_MANAGERS: &[&str] = &["finder", "nautilus", "dolphin", "thunar", "nemo", "pcmanfm"];

/// `file.usb_bulk` never fires for these.
fn expected(proc: &Proc, root: &str, sep: char) -> bool {
    use super::super::allow::group::{ARCHIVER, PHOTO, SYNC_BACKUP};
    let manager = FILE_MANAGERS.contains(&proc.norm.as_str())
        && proc
            .exe_c
            .as_deref()
            .is_some_and(|e| e.starts_with("/usr/") || e.starts_with("/system/"));
    let own = proc.exe_c.as_deref().is_some_and(|e| under(e, root, sep));
    proc.system || proc.dev || proc.is(SYNC_BACKUP | ARCHIVER | PHOTO) || manager || own
}

impl Brain {
    /// `file.usb_bulk`: the read rate over the floor for two points while the app holds files on
    /// a removable volume (or works in one).
    pub(super) fn usb_bulk(
        &mut self,
        proc: &Proc,
        row: &Row,
        closed: &Closed,
        ctx: &Ctx<'_>,
    ) -> Option<Finding> {
        let read = row.rates[Metric::Read as usize];
        let up =
            row.rates[Metric::Up as usize].max(0.0) + row.rates[Metric::Conns as usize].max(0.0);
        let slot = self.bulk.entry(row.actor.clone()).or_default();
        slot.0 = if read >= ctx.settings.usb_bulk_mbps {
            slot.0.saturating_add(1)
        } else {
            0
        };
        if slot.0 < 2 || ctx.off.contains("file.usb_bulk") {
            return None;
        }
        if slot
            .1
            .is_some_and(|at| !old(ctx.now, at, Duration::from_secs(600)))
        {
            return None;
        }
        let sep = ctx.places.sep();
        let held = ctx.seen.roots(&row.actor, ctx.now);
        let canon = |r: &str| canon_str(r, ctx.places.windows);
        let (root, files) = held
            .iter()
            .map(|(r, n)| (canon(r), *n))
            .find(|(r, _)| ctx.places.removable.contains(r))
            .or_else(|| {
                let cwd = proc.cwd_c.as_deref()?;
                on_any(cwd, &ctx.places.removable, sep).map(|r| (r, 0))
            })?;
        if expected(proc, &root, sep) {
            return None;
        }
        slot.1 = Some(ctx.now);
        let sig = proc.exe_c.as_deref().and_then(|e| ctx.drives.signature(e));
        let unsigned = matches!(sig, Some(Signature::Unsigned | Signature::Invalid));
        let send = up > 0.0;
        let severity = if matches!(proc.ident, Identity::Unverified) {
            Severity::Medium
        } else if proc.odd || proc.fresh || unsigned || send {
            Severity::High
        } else if matches!(proc.ident, Identity::Verified(_))
            && proc
                .exe_c
                .as_deref()
                .is_some_and(|e| ctx.places.install_root(e))
        {
            Severity::Low
        } else {
            Severity::Medium
        };
        let drive = ctx
            .drives
            .get(&root)
            .map_or_else(|| root.to_uppercase(), |k| k.label(&root));
        let rate = value(Metric::Read, read);
        let title = format!(
            "{} is reading a removable drive in bulk ({rate})",
            proc.name
        );
        let mut text = format!("Read {rate} for {} points in a row", slot.0);
        if files > 0 {
            text.push_str(&format!(" while holding {files} files on {drive}"));
        } else {
            text.push_str(&format!(" while working in a folder on {drive}"));
        }
        if send {
            text.push_str("; it also sent data or opened new connections (copy and send)");
        }
        let key = format!("{}", ms(closed.start));
        Some(
            Finding::of("file.usb_bulk", severity, proc, ctx.procs, root, title)
                .evidence(key, text),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rates(up: f32, down: f32) -> Rates {
        let mut r = [0.0; 7];
        r[Metric::Up as usize] = up;
        r[Metric::Down as usize] = down;
        r
    }

    #[test]
    fn ransom_counts_two_and_upload_needs_ten_times_the_download() {
        let ransom = escalate(&ShapeIn {
            metric: Some(Metric::Write),
            docs_write: 6,
            ..ShapeIn::default()
        });
        assert_eq!(
            (ransom.steps, ransom.shaped, ransom.ransom),
            (2, true, true)
        );
        let r = rates(12.0, 1.0);
        let up = escalate(&ShapeIn {
            metric: Some(Metric::Up),
            rates: Some(&r),
            ..ShapeIn::default()
        });
        assert_eq!(up.steps, 1);
        let r = rates(12.0, 2.0);
        let even = escalate(&ShapeIn {
            metric: Some(Metric::Up),
            rates: Some(&r),
            ..ShapeIn::default()
        });
        assert_eq!(even.steps, 0);
    }

    #[test]
    fn doc_reads_removable_and_unverified() {
        let reads = escalate(&ShapeIn {
            metric: Some(Metric::Read),
            docs_read: 12,
            removable: Some("E:"),
            ..ShapeIn::default()
        });
        assert_eq!((reads.steps, reads.shaped), (2, true));
        let unverified = escalate(&ShapeIn {
            metric: Some(Metric::Read),
            docs_read: 12,
            removable: Some("E:"),
            unverified: true,
            ..ShapeIn::default()
        });
        assert_eq!(unverified.steps, 0);
        assert!(unverified.shaped);
    }
}
