//! WebDAV: Nextcloud, ownCloud, NAS and many online disks.

use std::sync::{Mutex, mpsc};

use anyhow::{Result, bail};
use ureq::http::Request;

use super::http::{self, Base, Reply, Xml};
use super::login::Challenge;
use super::{Config, Each, EntryKind, Item, Store, join};

/// Folders being listed at once.
const FOLDERS: usize = 6;

const ASK: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/><d:getlastmodified/></d:prop></d:propfind>"#;

pub struct Dav {
    agent: ureq::Agent,
    base: Base,
    user: String,
    password: String,
    /// Once the server asked for it.
    digest: Mutex<Option<(Challenge, u32)>>,
}

impl Dav {
    pub fn connect(c: &Config) -> Result<Self> {
        Ok(Self {
            agent: http::agent(c.certificate.as_deref())?,
            base: Base::parse(&c.address)?,
            user: c.user.clone(),
            password: c.password.clone(),
            digest: Mutex::new(None),
        })
    }

    fn url(&self, path: &[u8], dir: bool) -> String {
        let mut full = self.base.path.clone();
        if !path.is_empty() {
            full = join(&full, path);
        }
        if dir && !full.is_empty() {
            full.push(b'/');
        }
        self.base.url(&full)
    }

    fn authorization(&self, method: &str, url: &str) -> Option<String> {
        if self.user.is_empty() && self.password.is_empty() {
            return None;
        }
        let mut digest = self.digest.lock().unwrap_or_else(|e| e.into_inner());
        let Some((c, count)) = digest.as_mut() else {
            let login = format!("{}:{}", self.user, self.password);
            let login = data_encoding::BASE64.encode(login.as_bytes());
            return Some(format!("Basic {login}"));
        };
        *count += 1;
        let mut rand = [0u8; 12];
        getrandom::fill(&mut rand).ok()?;
        let uri = url.splitn(4, '/').nth(3).unwrap_or_default();
        Some(c.answer(
            (&self.user, &self.password),
            (method, &format!("/{uri}")),
            *count,
            &data_encoding::HEXLOWER.encode(&rand),
        ))
    }

    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &'static str,
    ) -> Result<Reply> {
        let once = || -> Result<Reply> {
            let mut r = Request::builder().method(method).uri(url);
            for (k, v) in headers {
                r = r.header(*k, *v);
            }
            if let Some(a) = self.authorization(method, url) {
                r = r.header("Authorization", a);
            }
            // Without a body, none is announced.
            Ok(if body.is_empty() {
                self.agent.run(r.body(())?)?
            } else {
                self.agent.run(r.body(body)?)?
            })
        };
        let r = once()?;
        if r.status().as_u16() != 401 {
            return Ok(r);
        }
        // Asks for the other way to sign in, or its challenge got old.
        let asked = r
            .headers()
            .get_all("www-authenticate")
            .iter()
            .filter_map(|v| Challenge::parse(v.to_str().ok()?))
            .next();
        let Some(c) = asked else { return Ok(r) };
        *self.digest.lock().unwrap_or_else(|e| e.into_inner()) = Some((c, 0));
        drop(r);
        once()
    }

    fn find(&self, url: &str, depth: &str) -> Result<Reply> {
        let headers = [
            ("Depth", depth),
            ("Content-Type", "application/xml; charset=utf-8"),
        ];
        self.send("PROPFIND", url, &headers, ASK)
    }

    fn content(&self, dir: &[u8]) -> Result<Vec<Item>> {
        let mut r = self.find(&self.url(dir, true), "1")?;
        match r.status().as_u16() {
            207 => {}
            200 | 405 | 501 => bail!("this address does not speak WebDAV"),
            _ => return Err(http::refused(&mut r, "listing")),
        }
        let text = http::text(&mut r)?;
        Ok(items(&text))
    }

    /// Done, or why not. 207: only in part.
    fn done(mut r: Reply, what: &str) -> Result<()> {
        match r.status().as_u16() {
            207 => bail!("{what}: the server did it only in part"),
            200..=299 => Ok(()),
            405 | 501 => bail!("{what}: not possible on this server"),
            409 | 412 => bail!("{what}: something else is there"),
            423 => bail!("{what}: locked"),
            _ => Err(http::refused(&mut r, what)),
        }
    }
}

/// The items of an answer, without the folder itself.
pub(super) fn items(text: &str) -> Vec<Item> {
    let all = answers(text);
    // The folder itself has the shortest path (a proxy may show another one
    // than was asked for).
    let own = all.iter().map(|(p, _)| p.len()).min();
    all.into_iter()
        .filter(|(p, _)| Some(p.len()) != own)
        .map(|(_, i)| i)
        .collect()
}

/// All of them, each with its path.
fn answers(text: &str) -> Vec<(Vec<u8>, Item)> {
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
                    md5: None,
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
    all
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
                        let found = this.content(&dir);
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
        let url = self.url(path, false);
        let ask = |range: &str| {
            // As it is, not compressed.
            let headers = [("Range", range), ("Accept-Encoding", "identity")];
            self.send("GET", &url, &headers, "")
        };
        http::read(&ask, (offset, len, size), each)
    }

    fn list(&mut self, dir: &[u8]) -> Result<Vec<Item>> {
        self.content(dir)
    }

    fn stat(&mut self, path: &[u8]) -> Result<Option<Item>> {
        let name = path.rsplit(|b| *b == b'/').next().unwrap_or_default();
        let mut r = self.find(&self.url(path, false), "0")?;
        match r.status().as_u16() {
            404 => return Ok(None),
            207 => {
                let mut all = answers(&http::text(&mut r)?);
                if all.len() == 1
                    && let Some((_, i)) = all.pop()
                    && i.name == name
                {
                    return Ok(Some(i));
                }
            }
            _ => {}
        }
        // Some servers want folders to be asked for as such.
        Ok(self
            .content(&path[..path.len().saturating_sub(name.len() + 1)])?
            .into_iter()
            .find(|i| i.name == name))
    }

    fn mkdir(&mut self, path: &[u8]) -> Result<()> {
        Self::done(
            self.send("MKCOL", &self.url(path, true), &[], "")?,
            "new folder",
        )
    }

    fn rename(&mut self, from: &[u8], to: &[u8], is_dir: bool) -> Result<()> {
        let to = self.url(to, is_dir);
        let headers = [("Destination", to.as_str()), ("Overwrite", "F")];
        let r = self.send("MOVE", &self.url(from, is_dir), &headers, "")?;
        Self::done(r, "moving")
    }

    fn remove(&mut self, path: &[u8], is_dir: bool) -> Result<()> {
        // The server would delete a folder with all it holds.
        if is_dir && !self.content(path)?.is_empty() {
            bail!("this folder is not empty");
        }
        Self::done(
            self.send("DELETE", &self.url(path, is_dir), &[], "")?,
            "deleting",
        )
    }
}
