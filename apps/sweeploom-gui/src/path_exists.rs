//! "Does this path still exist" for lists that paint every frame.
//!
//! A stat per row per frame would hit the disk (or a network share) sixty times a
//! second. Answers live for [`TTL`], so a deleted folder leaves a list within that
//! time and a visible list costs a handful of stats per interval.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long an answer is trusted.
pub(crate) const TTL: Duration = Duration::from_secs(20);

/// Most paths remembered; older answers are dropped past this.
const MAX_ENTRIES: usize = 512;

/// Answers keyed by path.
pub(crate) struct ExistsCache {
    entries: Mutex<HashMap<PathBuf, (Instant, bool)>>,
    probe: fn(&Path) -> bool,
}

impl Default for ExistsCache {
    fn default() -> Self {
        Self::with_probe(on_disk)
    }
}

/// The real check. An unreadable path counts as present: hiding a folder because
/// access was denied would be worse than listing one that is gone.
fn on_disk(path: &Path) -> bool {
    path.try_exists().unwrap_or(true)
}

impl ExistsCache {
    /// A cache that asks `probe` on a miss.
    pub(crate) fn with_probe(probe: fn(&Path) -> bool) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            probe,
        }
    }

    /// Cached answer, or a fresh stat when the entry is missing or older than [`TTL`].
    pub(crate) fn exists(&self, path: &Path) -> bool {
        self.exists_at(path, Instant::now())
    }

    fn exists_at(&self, path: &Path, now: Instant) -> bool {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((at, answer)) = entries.get(path)
            && now.saturating_duration_since(*at) < TTL
        {
            return *answer;
        }
        let answer = (self.probe)(path);
        if entries.len() >= MAX_ENTRIES {
            entries.retain(|_, (at, _)| now.saturating_duration_since(*at) < TTL);
        }
        entries.insert(path.to_path_buf(), (now, answer));
        answer
    }

    /// Forget everything, after the app itself deleted or moved something.
    #[allow(dead_code)]
    pub(crate) fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static PROBES: AtomicUsize = AtomicUsize::new(0);

    fn gone(_: &Path) -> bool {
        PROBES.fetch_add(1, Ordering::SeqCst);
        false
    }

    #[test]
    fn answers_are_cached_until_the_ttl() {
        let cache = ExistsCache::with_probe(gone);
        let path = Path::new("/definitely/not/here");
        let t0 = Instant::now();
        let before = PROBES.load(Ordering::SeqCst);
        assert!(!cache.exists_at(path, t0));
        for step in 1..50 {
            assert!(!cache.exists_at(path, t0 + Duration::from_millis(step * 100)));
        }
        assert_eq!(
            PROBES.load(Ordering::SeqCst) - before,
            1,
            "one stat, not fifty"
        );
        assert!(!cache.exists_at(path, t0 + TTL));
        assert_eq!(
            PROBES.load(Ordering::SeqCst) - before,
            2,
            "asked again after the TTL"
        );
    }

    #[test]
    fn the_real_probe_sees_files_and_their_removal() {
        let dir = std::env::temp_dir().join(format!("sweeploom-exists-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = ExistsCache::default();
        let t0 = Instant::now();
        assert!(cache.exists_at(&dir, t0));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(
            cache.exists_at(&dir, t0 + Duration::from_secs(1)),
            "still cached"
        );
        assert!(!cache.exists_at(&dir, t0 + TTL), "gone after the TTL");
        cache.clear();
        assert!(!cache.exists(&dir));
    }
}
