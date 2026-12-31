//! The file explorer: a folder's contents and one entry's details.

use axum::{
    extract::{Path, Query, State},
    response::Response,
};
use gemello_core::browse::{self, Filter, Options, Sort};
use gemello_core::query;
use serde::Deserialize;

use crate::AppState;

#[derive(Deserialize)]
pub(crate) struct ListQuery {
    node: i64,
    #[serde(default)]
    sort: Option<String>,
    #[serde(default)]
    desc: bool,
    #[serde(default)]
    filter: Option<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    limit: Option<usize>,
}

pub(crate) async fn list(State(s): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let o = Options {
        sort: match q.sort.as_deref() {
            Some("size") => Sort::Size,
            Some("date") => Sort::Date,
            _ => Sort::Name,
        },
        desc: q.desc,
        filter: match q.filter.as_deref() {
            Some("dup") => Filter::Duplicated,
            Some("unique") => Filter::Unique,
            _ => Filter::All,
        },
        offset: q.offset,
        limit: q.limit.unwrap_or(200).clamp(1, 1000),
    };
    crate::query(s, move |idx| browse::list(idx, q.node, &o)).await
}

pub(crate) async fn entry(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    crate::query(s, move |idx| browse::details(idx, id)).await
}

#[derive(Deserialize)]
pub(crate) struct FindQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    under: Option<i64>,
    #[serde(default)]
    sort: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

/// Search with criteria (`type:vidéo taille>1G doublon:oui`…).
pub(crate) async fn find(State(s): State<AppState>, Query(q): Query<FindQuery>) -> Response {
    let order = match q.sort.as_deref() {
        Some("name") => query::Order::Name,
        Some("date") => query::Order::Date,
        _ => query::Order::Size,
    };
    let limit = q.limit.unwrap_or(200).clamp(1, 1000);
    crate::query(s, move |idx| query::find(idx, &q.q, q.under, order, limit)).await
}

pub(crate) async fn saved(State(s): State<AppState>) -> Response {
    crate::query(s, query::saved).await
}

/// Replaces the saved searches (the list is small and edited as a whole).
pub(crate) async fn set_saved(
    State(s): State<AppState>,
    axum::Json(list): axum::Json<Vec<query::Saved>>,
) -> Response {
    let list: Vec<query::Saved> = list
        .into_iter()
        .filter(|x| !x.name.trim().is_empty() && !x.query.trim().is_empty())
        .take(100)
        .collect();
    crate::query(s, move |idx| query::set_saved(idx, &list)).await
}

#[derive(serde::Serialize)]
struct Counted {
    items: u64,
    bytes: u64,
}

/// How many entries a search finds, and their size (clean-up cards).
pub(crate) async fn count(State(s): State<AppState>, Query(q): Query<FindQuery>) -> Response {
    let results = s.results.clone();
    crate::query(s, move |idx| {
        // It reads the whole index: kept until the next analysis.
        let key = format!("count/{}/{:?}", q.q, q.under);
        let n = results.get(idx, key, move |i| query::count(i, &q.q, q.under))?;
        let (items, bytes) = *n;
        Ok(Counted { items, bytes })
    })
    .await
}
