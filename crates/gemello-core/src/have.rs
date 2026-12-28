//! "Do I have it already?": files from elsewhere (a memory card, a download,
//! an attachment) looked up by their fingerprint, computed where they are.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::browse::{Copy, copies_of, past_places};
use crate::index::{Index, IndexError};
use crate::util::from_hex;

/// At most this many files per question.
pub const MAX: usize = 5000;

#[derive(Debug, Clone, Deserialize)]
pub struct Ask {
    pub size: u64,
    /// BLAKE3-256, hex; without it only the size is looked up.
    #[serde(default)]
    pub hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Nothing of this size, or of these contents, was ever seen.
    New,
    /// Something of this size is known: the fingerprint is needed.
    NeedHash,
    /// There are copies now.
    Have,
    /// Deleted on purpose through Gemello.
    Deleted,
    /// Was somewhere and is no more.
    Had,
    /// Not found, but files of this size are not fingerprinted yet.
    Unsure,
    Empty,
}

#[derive(Debug, Clone, Serialize)]
pub struct Answer {
    pub status: Status,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub copies: Vec<Copy>,
    /// Where it used to be, and until when.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub past: Vec<(String, i64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<i64>,
}

pub fn check(index: &Index, asks: &[Ask]) -> Result<Vec<Answer>, IndexError> {
    asks.iter().take(MAX).map(|a| one(index, a)).collect()
}

fn answer(status: Status) -> Answer {
    Answer {
        status,
        copies: Vec::new(),
        past: Vec::new(),
        deleted: None,
    }
}

fn one(index: &Index, a: &Ask) -> Result<Answer, IndexError> {
    if a.size == 0 {
        return Ok(answer(Status::Empty));
    }
    let size = a.size as i64;
    let conn = &index.conn;
    let Some(hash) = a
        .hash
        .as_deref()
        .and_then(from_hex)
        .filter(|h| h.len() == 32)
    else {
        let known = conn
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM entries WHERE kind = 0 AND size = ?1)
                     OR EXISTS (SELECT 1 FROM gone WHERE size = ?1)
                     OR EXISTS (SELECT 1 FROM deleted WHERE size = ?1)",
            )?
            .query_row([size], |r| r.get::<_, bool>(0))?;
        return Ok(answer(if known { Status::NeedHash } else { Status::New }));
    };
    let copies = copies_of(index, &hash, -1)?;
    let past = past_places(index, &hash, 10)?;
    let deleted = conn
        .prepare_cached("SELECT added FROM deleted WHERE full_h = ?1")?
        .query_row([&hash], |r| r.get::<_, i64>(0))
        .optional()?;
    let status = if !copies.is_empty() {
        Status::Have
    } else if deleted.is_some() {
        Status::Deleted
    } else if !past.is_empty() {
        Status::Had
    } else if conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM entries WHERE kind = 0 AND size = ?1 AND full_h IS NULL)",
        )?
        .query_row(params![size], |r| r.get::<_, bool>(0))?
    {
        Status::Unsure
    } else {
        Status::New
    };
    Ok(Answer {
        status,
        copies,
        past,
        deleted,
    })
}
