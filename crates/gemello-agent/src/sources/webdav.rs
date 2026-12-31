//! WebDAV: Nextcloud, ownCloud, NAS and many online disks.

use std::sync::{Mutex, mpsc};

use anyhow::{Result, bail};
use ureq::http::Request;

use super::http::{self, Base, Xml};
use super::{Config, Each, EntryKind, Item, Store, join};

/// Folders being listed at once.
const FOLDERS: usize = 6;

const ASK: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/><d:getlastmodified/></d:prop></d:propfind>"#;

pub struct Dav {
    agent: ureq::Agent,
    base: Base,
    auth: Option<String>,
}

impl Dav {
    pub fn connect(c: &Config) -> Result<Self> {
        let login = format!("{}:{}", c.user, c.password);
        Ok(Self {
            agent: http::agent(),
            base: Base::parse(&c.address)?,
            auth: (login != ":")
                .then(|| format!("Basic {}", data_encoding::BASE64.encode(login.as_bytes()))),
        })
    }

    fn request(&self, method: &str, path: &[u8], dir: bool) -> ureq::http::request::Builder {
        let mut full = self.base.path.clone();
        if !path.is_empty() {
            full = join(&full, path);
        }
        if dir && !full.is_empty() {
            full.push(b'/');
        }
        let mut r = Request::builder().method(method).uri(self.base.url(&full));
        if let Some(a) = &self.auth {
            r = r.header("Authorization", a);
        }
        r
    }

    fn list(&self, dir: &[u8]) -> Result<Vec<Item>> {
        let r = self
            .request("PROPFIND", dir, true)
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(ASK)?;
        let mut r = self.agent.run(r)?;
        match r.status().as_u16() {
            207 => {}
            200 | 405 | 501 => bail!("this address does not speak WebDAV"),
            _ => return Err(http::refused(&mut r, "listing")),
        }
        let text = http::text(&mut r)?;
        Ok(items(&text))
    }
}

/// The items of an answer, without the folder itself.
pub(super) fn items(text: &str) -> Vec<Item> {
    let mut all: Vec<(Vec<u8>, Item)> = Vec::new();
    let mut href = String::new();
    let mut item = None;
    let mut said = String::new();
    http::xml(text, &mut |x| match x {
        Xml::Open(name) => {
            said.clear();
            if name == "response" {
                href.clear();
                item = Some(Item {
                    name: Vec::new(),
                    kind: EntryKind::File,
                    size: 0,
                    mtime: 0,
                });
            } else if name == "collection"
                && let Some(i) = &mut item
            {
                i.kind = EntryKind::Dir;
            }
        }
        Xml::Text(t) => said.push_str(&t),
        Xml::Close(name) => {
            let said = std::mem::take(&mut said);
            let Some(i) = &mut item else { return };
            match name {
                "href" => href = said,
                "getcontentlength" => i.size = said.trim().parse().unwrap_or(i.size),
                "getlastmodified" => i.mtime = http::date(&said),
                "response" => {
                    // An address, or its path only.
                    let path = href.trim();
                    let path = match path.split_once("://") {
                        Some((_, r)) => r.find('/').map_or("", |i| &r[i..]),
                        None => path,
                    };
                    let path = http::decode(path.trim_end_matches('/').as_bytes());
                    if let Some(mut i) = item.take() {
                        i.name = path.rsplit(|b| *b == b'/').next().unwrap_or(&[]).to_vec();
                        if i.kind == EntryKind::Dir {
                            i.size = 0;
                        }
                        all.push((path, i));
                    }
                }
                _ => {}
            }
        }
    });
    // The folder itself has the shortest path (a proxy may show another one
    // than was asked for).
    let own = all.iter().map(|(p, _)| p.len()).min();
    all.into_iter()
        .filter(|(p, _)| Some(p.len()) != own)
        .map(|(_, i)| i)
        .collect()
}

impl Store for Dav {
    fn walk(&mut self, each: Each) -> Result<()> {
        let (jobs, todo) = mpsc::channel::<Vec<u8>>();
        let todo = Mutex::new(todo);
        let (tx, rx) = mpsc::sync_channel(FOLDERS);
        let this = &*self;
        std::thread::scope(|s| {
            // Moved in: dropped on return, which ends the workers.
            let (jobs, rx) = (jobs, rx);
            for _ in 0..FOLDERS {
                let (todo, tx) = (&todo, tx.clone());
                s.spawn(move || {
                    loop {
                        let dir = todo.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        let Ok(dir) = dir else { return };
                        let found = this.list(&dir);
                        if tx.send((dir, found)).is_err() {
                            return;
                        }
                    }
                });
            }
            drop(tx);
            let _ = jobs.send(Vec::new());
            let mut left = 1;
            while left > 0 {
                let Ok((dir, found)) = rx.recv() else {
                    bail!("listing stopped");
                };
                left -= 1;
                match &found {
                    Ok(items) => {
                        for i in items.iter().filter(|i| i.kind == EntryKind::Dir) {
                            left += 1;
                            let _ = jobs.send(join(&dir, &i.name));
                        }
                    }
                    Err(_) if dir.is_empty() => return found.map(|_| ()),
                    Err(_) => {}
                }
                if !each(&dir, found) {
                    return Ok(());
                }
            }
            Ok(())
        })
    }

    fn read(
        &mut self,
        path: &[u8],
        offset: u64,
        len: u64,
        size: u64,
        each: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<()> {
        let request = |range: &str| {
            Ok(self
                .request("GET", path, false)
                .header("Range", range)
                // As it is, not compressed.
                .header("Accept-Encoding", "identity")
                .body(())?)
        };
        http::read(&self.agent, &request, (offset, len, size), each)
    }
}
