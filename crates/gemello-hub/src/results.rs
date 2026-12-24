//! Results derived from the analysis (twins, inclusions, empty folders),
//! kept until the next analysis.
//!
//! Computing them walks the whole index: seconds to tens of seconds on
//! millions of files, for every page load. They only change when an analysis
//! completes, or when a disk comes or goes (paths and "online" flags).

use std::any::Any;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gemello_core::{Index, index::IndexError, volume};

/// What cached results depend on: the analysis and the mounted disks.
type Stamp = (u64, Vec<PathBuf>);

type Entry = (Stamp, Arc<dyn Any + Send + Sync>);

#[derive(Clone, Default)]
pub(crate) struct Results {
    cache: Arc<Mutex<HashMap<String, Entry>>>,
    /// One computation per key at a time: a page opened while the result is
    /// being computed (in the background) waits for it instead of redoing it.
    computing: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
}

impl Results {
    /// The result cached under `key`, computed by `f` when missing or stale.
    pub(crate) fn get<T, F>(&self, index: &Index, key: String, f: F) -> Result<Arc<T>, IndexError>
    where
        T: Send + Sync + 'static,
        F: FnOnce(&Index) -> Result<T, IndexError>,
    {
        let stamp = (index.analysis_generation()?, volume::mount_points());
        if let Some(v) = self.cached(&key, &stamp) {
            return Ok(v);
        }
        let lock = self
            .computing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(key.clone())
            .or_default()
            .clone();
        let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = self.cached(&key, &stamp) {
            return Ok(v);
        }
        let v = Arc::new(f(index)?);
        let mut map = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (s, _)| *s == stamp);
        map.insert(key, (stamp, v.clone()));
        Ok(v)
    }

    fn cached<T: Send + Sync + 'static>(&self, key: &str, stamp: &Stamp) -> Option<Arc<T>> {
        let map = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let (s, v) = map.get(key)?;
        if s != stamp {
            return None;
        }
        v.clone().downcast::<T>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn computed_once_per_analysis() {
        let mut idx = Index::open_in_memory().unwrap();
        let results = Results::default();
        let runs = AtomicUsize::new(0);
        let compute = |_: &Index| Ok::<_, IndexError>(runs.fetch_add(1, Ordering::SeqCst));
        assert_eq!(*results.get(&idx, "k".into(), compute).unwrap(), 0);
        assert_eq!(*results.get(&idx, "k".into(), compute).unwrap(), 0);
        assert_eq!(*results.get(&idx, "other".into(), compute).unwrap(), 1);
        gemello_core::twins::analyze(&mut idx).unwrap();
        assert_eq!(*results.get(&idx, "k".into(), compute).unwrap(), 2);
        assert_eq!(runs.load(Ordering::SeqCst), 3);
    }
}
