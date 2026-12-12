//! The words of activity alerts and the per-app checks they need: skips, the removable drive,
//! local times and ratios.

use super::super::allow::group;
use super::super::procs::Proc;
use super::Metric;
use super::detect::Hit;
use super::files::on_any;
use super::judge::{Cand, Ctx};
use super::series::value;

/// Skipped per metric for these Verified groups; system and the dev set always.
pub(super) fn skipped(proc: &Proc, metric: Metric) -> bool {
    use group::{
        ARCHIVER, BROWSER, CLOUD_CLI, DOCKER_WSL, IDE_SHELL, P2P_CALLS_GAMES, PHOTO, SYNC_BACKUP,
        UPDATER,
    };
    if proc.system || proc.dev {
        return true;
    }
    let groups = match metric {
        Metric::Cpu => P2P_CALLS_GAMES | BROWSER | IDE_SHELL,
        Metric::Read => SYNC_BACKUP | ARCHIVER | PHOTO,
        Metric::Write => SYNC_BACKUP | ARCHIVER | UPDATER | DOCKER_WSL,
        Metric::Up => SYNC_BACKUP | CLOUD_CLI | P2P_CALLS_GAMES,
        Metric::Down => BROWSER | UPDATER | P2P_CALLS_GAMES | SYNC_BACKUP,
        Metric::Conns => BROWSER | P2P_CALLS_GAMES,
        Metric::Kids => IDE_SHELL | UPDATER,
    };
    let uploader = matches!(proc.norm.as_str(), "git" | "docker" | "rsync" | "scp");
    proc.is(groups) || (metric == Metric::Up && uploader)
}

/// The drive text when the exe, the cwd or the script is on a removable volume.
pub(super) fn removable(proc: &Proc, ctx: &Ctx<'_>) -> Option<String> {
    let sep = ctx.places.sep();
    let roots = &ctx.places.removable;
    if roots.is_empty() {
        return None;
    }
    let argv = ctx.argv.get(&proc.key).copied().unwrap_or(&[]);
    let script = super::usb::script_arg(&proc.norm, argv).map(|p| ctx.places.canon(&p));
    let paths = [
        proc.exe_c.as_deref(),
        proc.cwd_c.as_deref(),
        script.as_deref(),
    ];
    let root = paths
        .into_iter()
        .flatten()
        .find_map(|path| on_any(path, roots, sep))?;
    let label = ctx.drives.get(&root).map(|known| known.label(&root));
    Some(label.unwrap_or_else(|| root.to_uppercase()))
}

/// Local `14:02` of a unix ms time.
pub(super) fn hhmm(at_ms: u64, offset: i64) -> String {
    let secs = i64::try_from(at_ms / 1000).unwrap_or(0) + offset;
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}", day / 3600, (day % 3600) / 60)
}

fn ratio_text(ratio: f32) -> String {
    if ratio >= 10.0 {
        format!("{ratio:.0}")
    } else {
        format!("{ratio:.1}")
    }
}

/// The rule, the title and the first evidence line of a candidate.
pub(super) fn texts(c: &Cand<'_>, secs: f32, ctx: &Ctx<'_>) -> (&'static str, String, String) {
    let (name, word, rate) = (&c.proc.name, c.metric.word(), value(c.metric, c.x));
    match c.hit {
        Hit::Spike {
            typical,
            z,
            learning,
            ..
        } => {
            let (title, usual) = if learning {
                (
                    format!("{name}: {word} jumped to {rate} (its usual is not learned yet)"),
                    "SweepLoom is still learning this app's usual".to_owned(),
                )
            } else {
                let ratio = ratio_text(c.x / typical.max(1e-3));
                (
                    format!("{name}: {word} jumped to {rate} ({ratio}x its usual)"),
                    format!(
                        "usual at this time of day {} (z {z:.1})",
                        value(c.metric, typical)
                    ),
                )
            };
            let line = format!("{word} averaged {rate} over {secs:.0} s; {usual}");
            ("app.spike", title, line)
        }
        Hit::Trend { line, typical } => {
            let h = ctx.settings.horizon_min.clamp(1, 5);
            let title = format!("{name}: {word} is climbing and may spike within about {h} min");
            let text = format!(
                "{word} rose to {rate} over the last 5 min; usual {}, a spike would be {}",
                value(c.metric, typical),
                value(c.metric, line)
            );
            ("app.trend", title, text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_ratios_read_well() {
        assert_eq!(hhmm(1_800_000_000_000, 0), "08:00");
        assert_eq!(hhmm(1_800_000_000_000, 2 * 3600 + 120), "10:02");
        assert_eq!(hhmm(0, -3600), "23:00");
        assert_eq!(ratio_text(31.4), "31");
        assert_eq!(ratio_text(5.04), "5.0");
    }
}
