//! What a worker thread does for each job. No egui here.

use std::path::Path;

use sweeploom_vault::{CsvSource, Error};

use super::{Done, Job};
use crate::screens::vault::api::{Fail, FailKind, Probe, Res, VaultApi};
use crate::screens::vault_clip::ClipHold;

const DAY_MS: i64 = 86_400_000;
/// An import file larger than this is refused.
const MAX_CSV: u64 = 20 * 1024 * 1024;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// Run `job` against the vault.
pub(super) fn execute(api: &dyn VaultApi, job: Job) -> Done {
    let label = job.label();
    match run(api, job) {
        Ok(done) => done,
        Err(fail) => Done::Failed { label, fail },
    }
}

fn run(api: &dyn VaultApi, job: Job) -> Res<Done> {
    match job {
        Job::Load => load(api),
        Job::Unlock { folder, pass, idle } => {
            api.unlock(&folder, &pass, idle)?;
            Ok(opened(false, None))
        }
        Job::Create {
            folder,
            pass,
            idle,
            hello,
        } => {
            api.create(&folder, &pass, idle)?;
            Ok(opened(
                true,
                if hello { api.hello_bind().err() } else { None },
            ))
        }
        Job::Hello { folder, idle } => {
            api.hello_unlock(&folder, idle)?;
            Ok(opened(false, None))
        }
        Job::Prf { folder, idle } => {
            api.prf_unlock(&folder, idle)?;
            Ok(opened(false, None))
        }
        Job::PrfBind => {
            api.prf_bind()?;
            Ok(Done::Note("Passkey unlock stored.".to_owned()))
        }
        Job::HelloProbe => Ok(Done::HelloSupported {
            key: api.hello_supported(),
            verifier: api.hello_verifier(),
        }),
        Job::HelloBind => api.hello_bind().map(|()| Done::HelloSlot(true)),
        Job::HelloRemove => api.hello_remove().map(|()| Done::HelloSlot(false)),
        other => run_items(api, other),
    }
}

fn opened(created: bool, hello_failed: Option<Fail>) -> Done {
    Done::Opened {
        created,
        hello_failed,
    }
}

fn load(api: &dyn VaultApi) -> Res<Done> {
    let session = api.session()?;
    let folder = session
        .as_ref()
        .map(|state| state.folder.clone())
        .or_else(|| api.saved_folder());
    let probe = folder.as_deref().map(|dir| api.probe(dir));
    let slot = folder.as_deref().is_some_and(|dir| api.hello_slot(dir));
    let candidates = match (probe, folder.as_deref()) {
        (Some(Probe::NoFile), Some(dir)) => api.candidates(dir),
        _ => Vec::new(),
    };
    let old = folder
        .as_deref()
        .filter(|_| probe == Some(Probe::Present))
        .and_then(super::super::restore::old_format);
    Ok(Done::Loaded {
        probe: probe.unwrap_or(Probe::Present),
        old,
        folder,
        session,
        pins: api.pins().unwrap_or_default(),
        slot,
        candidates,
    })
}

fn run_items(api: &dyn VaultApi, job: Job) -> Res<Done> {
    let now = now_ms();
    Ok(match job {
        Job::Summaries { old_days } => Done::Summaries(api.summaries(now, old_days)?),
        Job::Reveal { name, field, secs } => {
            let value = api.secret(&name, &field)?;
            api.touch();
            Done::Revealed {
                name,
                field,
                value,
                secs,
            }
        }
        Job::Copy {
            name,
            field,
            label,
            secs,
        } => {
            let value = api.secret(&name, &field)?;
            api.touch();
            let hold = ClipHold::copy(&value, secs).map_err(|text| Fail::other(&text))?;
            Done::Copied { label, hold }
        }
        Job::Totp { name } => Done::TotpSeed {
            seed: api.secret(&name, "totp")?,
            name,
        },
        Job::Detail { name } => {
            let item = api.item(&name)?;
            Done::Detail {
                notes: item.notes.clone(),
                created_ms: item.created_ms,
                name,
            }
        }
        Job::FormSecret { name, field } => {
            let value = api.secret(&name, &field)?;
            api.touch();
            Done::FormSecret { name, field, value }
        }
        Job::Save { draft } => Done::Saved(api.save(&draft, now)?),
        Job::Favorite { name, on } => {
            api.set_favorite(&name, on)?;
            Done::Changed(if on {
                "Added to favorites."
            } else {
                "Removed from favorites."
            })
        }
        Job::Trash { name, title } => {
            api.trash(&name, now)?;
            Done::Trashed { name, title }
        }
        Job::Restore { name } => {
            api.restore(&name)?;
            Done::Changed("Restored.")
        }
        Job::Purge { name } => {
            api.purge(&name)?;
            Done::Changed("Deleted for good.")
        }
        Job::PurgeOld => Done::Purged(api.purge_old(now - 30 * DAY_MS)?),
        other => return run_rest(api, other, now),
    })
}

fn run_rest(api: &dyn VaultApi, job: Job, now: i64) -> Res<Done> {
    Ok(match job {
        Job::Import { path } => import_read(api, &path)?,
        Job::ImportRun { rows } => Done::Imported(api.import(rows, now)?),
        Job::ChangePass {
            current,
            new,
            rotate,
        } => {
            api.check_pass(&current)?;
            Done::Rekeyed(api.change_passphrase(&new, rotate)?)
        }
        Job::Pins => Done::Pins(api.pins()?),
        Job::Candidates { folder } => Done::Candidates(api.candidates(&folder)),
        Job::Pin { name, repo, paths } => {
            api.pin(&name, &repo, &paths)?;
            Done::Pins(api.pins()?)
        }
        Job::SyncPins => Done::Note(api.sync_pins()?),
        Job::RestoreFrom { folder, file, pass } => {
            api.restore_from(&folder, &file, &pass)?;
            Done::Restored
        }
        Job::Decide { id, approve } => {
            api.decide(&id, approve)?;
            Done::Decided
        }
        _ => Done::Note(String::new()),
    })
}

/// Read, parse and classify a CSV file. The error names a row and a column at most.
fn import_read(api: &dyn VaultApi, path: &Path) -> Res<Done> {
    let size = std::fs::metadata(path)
        .map_err(|_| Fail::other("That file could not be opened."))?
        .len();
    if size > MAX_CSV {
        return Err(Fail::other("That file is larger than 20 MB."));
    }
    let bytes = std::fs::read(path).map_err(|_| Fail::other("That file could not be read."))?;
    let (source, rows) = sweeploom_vault::parse_csv(&bytes).map_err(|error| match error {
        Error::Bad(text) => Fail::of(FailKind::Other, &text),
        other => Fail::from(other),
    })?;
    let statuses = api.classify(&rows)?;
    Ok(Done::ImportParsed {
        label: source_label(&source),
        rows,
        statuses,
    })
}

/// How the source is named on the preview.
#[must_use]
pub(super) fn source_label(source: &CsvSource) -> &'static str {
    match source {
        CsvSource::Chrome => "Chrome or Edge",
        CsvSource::Firefox => "Firefox",
        CsvSource::Bitwarden => "Bitwarden",
        CsvSource::OnePassword => "1Password",
        CsvSource::Generic(_) => "a CSV file",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_have_plain_names() {
        assert_eq!(source_label(&CsvSource::Chrome), "Chrome or Edge");
        assert_eq!(source_label(&CsvSource::OnePassword), "1Password");
    }

    #[test]
    fn a_missing_import_file_is_a_fixed_sentence() {
        let api = crate::screens::vault::api::NoApi;
        let result = import_read(&api, Path::new("C:\\no\\such\\file.csv"));
        match result {
            Err(fail) => assert!(!fail.text.contains("such")),
            Ok(_) => panic!("a missing file cannot import"),
        }
    }
}
