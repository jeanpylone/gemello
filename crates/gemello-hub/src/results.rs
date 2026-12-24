//! Results derived from the analysis (twins, inclusions, empty folders),
//! kept until the next analysis.
//!
//! Computing them walks the whole index: seconds to tens of seconds on
//! millions of files, for every page load. They only change when an analysis
//! completes, or when a disk comes or goes (paths and "online" flags).
//!
//! A page never waits for a result that was computed before: once the
//! analysis moves on, the previous result is served while the new one is
//! computed in the background. Only the very first computation of a key
//! makes its page wait.

use std::any::Any;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gemello_core::{Index, index::IndexError, volume};

use crate::pool::Pool;

/// What cached results depend on: the analysis, folder roles and settings,
/// and the mounted disks.
type Stamp = (u64, u64, Vec<PathBuf>);

fn stamp(index: &Index) -> Result<Stamp, IndexError> {
    Ok((
        index.analysis_generation()?,
        index.rules_generation()?,
        volume::mount_points(),
    ))
}

type Entry = (Stamp, Arc<dyn Any + Send + Sync>);

thread_local! {
    /// Set by [`Results::up_to_date`]: compute stale results now.
    static WAIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Clone, Default)]
pub(crate) struct Results {
    /// The latest result of each key, fresh or not.
    cache: Arc<Mutex<HashMap<String, Entry>>>,
    /// One computation per key at a time: a page opened while the result is
    /// being computed (in the background) waits for it instead of redoing it.
    computing: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    /// Where background refreshes get their connection; without it (tests),
    /// stale results are computed again before being served.
    pool: Option<Pool>,
}

impl Results {
    pub(crate) fn with_pool(pool: Pool) -> Self {
        Self {
            pool: Some(pool),
            ..Self::default()
        }
    }

    /// The result cached under `key`, computed by `f` when missing. A stale
    /// one is returned as is and refreshed in the background.
    pub(crate) fn get<T, F>(&self, index: &Index, key: String, f: F) -> Result<Arc<T>, IndexError>
    where
        T: Send + Sync + 'static,
        F: FnOnce(&Index) -> Result<T, IndexError> + Send + 'static,
    {
        let stamp = stamp(index)?;
        match self.cached::<T>(&key) {
            Some((s, v)) if s == stamp => return Ok(v),
            Some((_, v)) if self.pool.is_some() && !WAIT.get() => {
                self.refresh_in_background(key, f);
                return Ok(v);
            }
            _ => {}
        }
        self.compute(index, key, f)
    }

    /// Runs `f` with stale results computed again before being returned
    /// (after a change the user is waiting to see).
    pub(crate) fn up_to_date<R>(f: impl FnOnce() -> R) -> R {
        WAIT.set(true);
        let r = f();
        WAIT.set(false);
        r
    }

    /// Computes `key` unless another caller just did (or is doing) it.
    fn compute<T, F>(&self, index: &Index, key: String, f: F) -> Result<Arc<T>, IndexError>
    where
        T: Send + Sync + 'static,
        F: FnOnce(&Index) -> Result<T, IndexError>,
    {
        let lock = self.lock_of(&key);
        let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
        let stamp = stamp(index)?;
        if let Some((s, v)) = self.cached::<T>(&key)
            && s == stamp
        {
            return Ok(v);
        }
        let v = Arc::new(f(index)?);
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, (stamp, v.clone()));
        Ok(v)
    }

    fn refresh_in_background<T, F>(&self, key: String, f: F)
    where
        T: Send + Sync + 'static,
        F: FnOnce(&Index) -> Result<T, IndexError> + Send + 'static,
    {
        // Already being computed: that computation will store it.
        if self.lock_of(&key).try_lock().is_err() {
            return;
        }
        let this = self.clone();
        let Some(pool) = self.pool.clone() else {
            return;
        };
        std::thread::spawn(move || {
            let r = pool
                .get()
                .and_then(|idx| this.compute(&idx, key.clone(), f));
            if let Err(e) = r {
                tracing::debug!("{key} not refreshed: {e}");
            }
        });
    }

    fn lock_of(&self, key: &str) -> Arc<Mutex<()>> {
        self.computing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(key.to_owned())
            .or_default()
            .clone()
    }

    fn cached<T: Send + Sync + 'static>(&self, key: &str) -> Option<(Stamp, Arc<T>)> {
        let map = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let (s, v) = map.get(key)?;
        Some((s.clone(), v.clone().downcast::<T>().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    type Compute = Box<dyn FnOnce(&Index) -> Result<usize, IndexError> + Send>;

    fn counter() -> (Arc<AtomicUsize>, impl Fn() -> Compute + Clone) {
        let runs = Arc::new(AtomicUsize::new(0));
        let r = runs.clone();
        let make = move || {
            let r = r.clone();
            Box::new(move |_: &Index| Ok::<_, IndexError>(r.fetch_add(1, Ordering::SeqCst)))
                as Compute
        };
        (runs, make)
    }

    #[test]
    fn computed_once_per_analysis() {
        let mut idx = Index::open_in_memory().unwrap();
        let results = Results::default();
        let (runs, f) = counter();
        assert_eq!(*results.get(&idx, "k".into(), f()).unwrap(), 0);
        assert_eq!(*results.get(&idx, "k".into(), f()).unwrap(), 0);
        assert_eq!(*results.get(&idx, "other".into(), f()).unwrap(), 1);
        gemello_core::twins::analyze(&mut idx).unwrap();
        assert_eq!(*results.get(&idx, "k".into(), f()).unwrap(), 2);
        assert_eq!(runs.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn stale_result_served_then_refreshed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.db");
        let mut idx = Index::open(&path).unwrap();
        let pool = Pool::new(path.clone(), Index::open(&path).unwrap());
        let results = Results::with_pool(pool);
        let (runs, f) = counter();
        assert_eq!(*results.get(&idx, "k".into(), f()).unwrap(), 0);
        gemello_core::twins::analyze(&mut idx).unwrap();
        // The previous result, at once; the new one is computed meanwhile.
        assert_eq!(*results.get(&idx, "k".into(), f()).unwrap(), 0);
        for _ in 0..200 {
            if runs.load(Ordering::SeqCst) == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(*results.get(&idx, "k".into(), f()).unwrap(), 1);
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }
}
