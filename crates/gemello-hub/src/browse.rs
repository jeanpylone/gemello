//! The file explorer: a folder's contents and one entry's details.

use axum::{
    extract::{Path, Query, State},
    response::Response,
};
use gemello_core::browse::{self, Filter, Options, Sort};
use serde::Deserialize;

use crate::{AppState, query};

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
    query(s, move |idx| browse::list(idx, q.node, &o)).await
}

pub(crate) async fn entry(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    query(s, move |idx| browse::details(idx, id)).await
}
