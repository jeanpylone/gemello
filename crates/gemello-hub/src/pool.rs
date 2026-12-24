//! Connections to the index for API requests.
//!
//! SQLite in WAL mode lets readers run side by side: one connection per
//! concurrent request, instead of a single shared one that made every request
//! of a page wait for the previous one (seconds each on a large index).

use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gemello_core::{Index, index::IndexError};

/// Idle connections kept open for reuse (their statement caches stay warm).
const MAX_IDLE: usize = 8;

#[derive(Clone)]
pub(crate) struct Pool {
    path: PathBuf,
    idle: Arc<Mutex<Vec<Index>>>,
}

impl Pool {
    pub(crate) fn new(path: PathBuf, first: Index) -> Self {
        Self {
            path,
            idle: Arc::new(Mutex::new(vec![first])),
        }
    }

    /// An idle connection, or a new one.
    pub(crate) fn get(&self) -> Result<Conn, IndexError> {
        let idle = self.idle.lock().unwrap_or_else(|e| e.into_inner()).pop();
        let index = match idle {
            Some(i) => i,
            None => Index::open(&self.path)?,
        };
        Ok(Conn {
            index: Some(index),
            pool: self.idle.clone(),
        })
    }
}

/// A connection, returned to the pool when dropped.
pub(crate) struct Conn {
    index: Option<Index>,
    pool: Arc<Mutex<Vec<Index>>>,
}

impl Deref for Conn {
    type Target = Index;
    fn deref(&self) -> &Index {
        self.index.as_ref().expect("connection taken")
    }
}

impl DerefMut for Conn {
    fn deref_mut(&mut self) -> &mut Index {
        self.index.as_mut().expect("connection taken")
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        if let Some(i) = self.index.take() {
            let mut idle = self.pool.lock().unwrap_or_else(|e| e.into_inner());
            if idle.len() < MAX_IDLE {
                idle.push(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connections_are_reused_and_concurrent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("i.db");
        let pool = Pool::new(path.clone(), Index::open(&path).unwrap());
        let a = pool.get().unwrap();
        let b = pool.get().unwrap(); // while `a` is held: a second connection
        assert_eq!(a.schema_version().unwrap(), b.schema_version().unwrap());
        drop(a);
        drop(b);
        assert_eq!(pool.idle.lock().unwrap().len(), 2);
        let _c = pool.get().unwrap();
        assert_eq!(pool.idle.lock().unwrap().len(), 1);
    }
}
