//! S3 and what speaks like it (MinIO, Backblaze B2, Wasabi, Scaleway, OVH…).

use std::collections::{BTreeMap, HashMap, VecDeque};

use anyhow::{Result, bail};
use sha2::{Digest, Sha256};
use ureq::http::Request;

use super::http::{self, Base, Reply, Xml, encode};
use super::{Config, Each, EntryKind, Item, Store, join, valid};

pub struct Bucket {
    agent: ureq::Agent,
    base: Base,
    bucket: Vec<u8>,
    /// Ends with `/`, unless empty.
    prefix: Vec<u8>,
    keys: Option<(String, String)>,
    region: String,
}

/// What of the address holds the region: `s3.eu-west-3.amazonaws.com`,
/// `s3.fr-par.scw.cloud`, `s3.us-west-004.backblazeb2.com`.
fn region_of(host: &str) -> &str {
    let mut p = host.split(':').next().unwrap_or(host).split('.');
    match (p.next(), p.next(), p.next(), p.next()) {
        (Some("s3"), Some(r), Some(_), Some(_)) => r,
        _ => "us-east-1",
    }
}

impl Bucket {
    pub fn connect(c: &Config) -> Result<Self> {
        let base = Base::parse(&c.address)?;
        let (bucket, prefix) = match base.path.iter().position(|b| *b == b'/') {
            Some(i) => (&base.path[..i], [&base.path[i + 1..], b"/"].concat()),
            None => (&base.path[..], Vec::new()),
        };
        if bucket.is_empty() {
            bail!("the address must end with the name of the bucket");
        }
        if c.user.is_empty() != c.password.is_empty() {
            bail!("the access key and its secret go together");
        }
        let region = if c.region.is_empty() {
            region_of(&base.authority).to_string()
        } else {
            c.region.clone()
        };
        Ok(Self {
            agent: http::agent(c.certificate.as_deref())?,
            bucket: bucket.to_vec(),
            prefix,
            keys: (!c.user.is_empty()).then(|| (c.user.clone(), c.password.clone())),
            region,
            base,
        })
    }

    /// A signed GET. `query` in alphabetical order.
    fn get(&self, key: &[u8], query: &[(&str, &str)], range: Option<&str>) -> Result<Request<()>> {
        let mut path = self.bucket.clone();
        if !key.is_empty() {
            path.push(b'/');
            path.extend_from_slice(key);
        }
        let query = query
            .iter()
            .map(|(k, v)| format!("{k}={}", encode(v.as_bytes(), b"")))
            .collect::<Vec<_>>()
            .join("&");
        let mut url = self.base.url(&path);
        if !query.is_empty() {
            url = format!("{url}?{query}");
        }
        let mut r = Request::builder().uri(url);
        if let Some(v) = range {
            r = r.header("Range", v).header("Accept-Encoding", "identity");
        }
        if let Some((user, secret)) = &self.keys {
            let now = stamp(gemello_core::util::now_secs());
            let canon = format!("/{}", encode(&path, b"/"));
            let s = Sign {
                host: &self.base.authority,
                region: &self.region,
                now: &now,
                user,
                secret,
            };
            r = r
                .header("x-amz-date", &now)
                .header("x-amz-content-sha256", EMPTY)
                .header("Authorization", s.header(&canon, &query, range));
        }
        Ok(r.body(())?)
    }

    fn page(&self, after: Option<&str>) -> Result<(Vec<Object>, Option<String>)> {
        let prefix = String::from_utf8_lossy(&self.prefix).into_owned();
        let mut q = Vec::new();
        if let Some(t) = after {
            q.push(("continuation-token", t));
        }
        q.extend([
            ("encoding-type", "url"),
            ("list-type", "2"),
            ("prefix", &prefix),
        ]);
        let mut r = self.agent.run(self.get(b"", &q, None)?)?;
        if r.status().as_u16() != 200 {
            return Err(why(&mut r));
        }
        Ok(objects(&http::text(&mut r)?))
    }
}

/// S3 says more than a number.
fn why(r: &mut Reply) -> anyhow::Error {
    let (mut code, mut message, mut said) = (String::new(), String::new(), String::new());
    if let Ok(t) = http::text(r) {
        http::xml(&t, &mut |x| match x {
            Xml::Open(_) => said.clear(),
            Xml::Text(t) => said.push_str(&t),
            Xml::Close("Code") => code = std::mem::take(&mut said),
            Xml::Close("Message") => message = std::mem::take(&mut said),
            Xml::Close(_) => {}
        });
    }
    if code.is_empty() {
        return http::refused(r, "listing");
    }
    anyhow::anyhow!("{message} ({code})")
}

pub(super) struct Object {
    pub key: Vec<u8>,
    pub size: u64,
    pub mtime: i64,
    /// Its `ETag`, when it is one (not for files sent in parts).
    pub md5: Option<[u8; 16]>,
}

/// A page of a listing, and where the next one starts.
pub(super) fn objects(text: &str) -> (Vec<Object>, Option<String>) {
    let mut out = Vec::new();
    let mut now: Option<Object> = None;
    let (mut more, mut next) = (false, None);
    let mut said = String::new();
    http::xml(text, &mut |x| match x {
        Xml::Open(name) => {
            said.clear();
            if name == "Contents" {
                now = Some(Object {
                    key: Vec::new(),
                    size: 0,
                    mtime: 0,
                    md5: None,
                });
            }
        }
        Xml::Text(t) => said.push_str(&t),
        Xml::Close(name) => {
            let said = std::mem::take(&mut said);
            match (name, &mut now) {
                ("Contents", _) => out.extend(now.take()),
                // Encoded as in a form.
                ("Key", Some(o)) => o.key = http::decode(said.replace('+', " ").as_bytes()),
                ("Size", Some(o)) => o.size = said.trim().parse().unwrap_or(0),
                ("LastModified", Some(o)) => o.mtime = http::date(&said),
                ("ETag", Some(o)) => {
                    let hex = said.trim().trim_matches('"').as_bytes();
                    let sum = data_encoding::HEXLOWER_PERMISSIVE.decode(hex);
                    o.md5 = sum.ok().and_then(|m| m.try_into().ok());
                }
                ("IsTruncated", None) => more = said.trim() == "true",
                ("NextContinuationToken", None) => next = Some(said),
                _ => {}
            }
        }
    });
    (out, next.filter(|_| more))
}

impl Store for Bucket {
    fn walk(&mut self, each: Each) -> Result<()> {
        // Keys are flat: folders are made of their `/`.
        let mut dirs: HashMap<Vec<u8>, BTreeMap<Vec<u8>, Item>> = HashMap::new();
        let mut after = None;
        loop {
            let (page, next) = self.page(after.as_deref())?;
            for o in page {
                let Some(rel) = o.key.strip_prefix(&self.prefix[..]) else {
                    continue;
                };
                let mut parts: Vec<&[u8]> = rel.split(|b| *b == b'/').collect();
                // `folder/`: an empty object that stands for the folder.
                let file = parts.pop().filter(|n| !n.is_empty());
                if !parts.iter().copied().chain(file).all(valid) {
                    continue;
                }
                let mut dir = Vec::new();
                for p in parts {
                    let item = Item {
                        name: p.to_vec(),
                        kind: EntryKind::Dir,
                        size: 0,
                        mtime: 0,
                        md5: None,
                    };
                    let sub = join(&dir, p);
                    dirs.entry(dir).or_default().insert(p.to_vec(), item);
                    dir = sub;
                }
                if let Some(name) = file {
                    // A folder and an object may have the same name.
                    dirs.entry(dir)
                        .or_default()
                        .entry(name.to_vec())
                        .or_insert(Item {
                            name: name.to_vec(),
                            kind: EntryKind::File,
                            size: o.size,
                            mtime: o.mtime,
                            md5: o.md5,
                        });
                }
            }
            match next {
                Some(n) => after = Some(n),
                None => break,
            }
        }
        let mut queue = VecDeque::from([Vec::new()]);
        while let Some(dir) = queue.pop_front() {
            let items: Vec<Item> = dirs
                .remove(&dir)
                .unwrap_or_default()
                .into_values()
                .collect();
            queue.extend(
                items
                    .iter()
                    .filter(|i| i.kind == EntryKind::Dir)
                    .map(|i| join(&dir, &i.name)),
            );
            if !each(&dir, Ok(items)) {
                break;
            }
        }
        Ok(())
    }

    fn read(
        &mut self,
        path: &[u8],
        offset: u64,
        len: u64,
        size: u64,
        each: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<()> {
        let key = [&self.prefix[..], path].concat();
        let ask = |range: &str| Ok(self.agent.run(self.get(&key, &[], Some(range))?)?);
        http::read(&ask, (offset, len, size), each)
    }

    fn list(&mut self, dir: &[u8]) -> Result<Vec<Item>> {
        // Folders do not exist there: all is listed.
        let mut found = Vec::new();
        self.walk(&mut |d, items| {
            if d != dir {
                return true;
            }
            found = items.unwrap_or_default();
            false
        })?;
        Ok(found)
    }
}

// ---------------------------------------------------------------------------
// AWS Signature Version 4

/// SHA-256 of nothing: requests have no body.
const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

fn hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let inner = Sha256::new()
        .chain_update(k.map(|b| b ^ 0x36))
        .chain_update(data)
        .finalize();
    Sha256::new()
        .chain_update(k.map(|b| b ^ 0x5c))
        .chain_update(inner)
        .finalize()
        .into()
}

/// `20130524T000000Z`.
fn stamp(secs: i64) -> String {
    let (y, m, d) = gemello_core::util::civil(secs);
    let t = secs.rem_euclid(86400);
    format!(
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z",
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

pub(super) struct Sign<'a> {
    pub host: &'a str,
    pub region: &'a str,
    pub now: &'a str,
    pub user: &'a str,
    pub secret: &'a str,
}

impl Sign<'_> {
    pub fn header(&self, path: &str, query: &str, range: Option<&str>) -> String {
        let hex = data_encoding::HEXLOWER;
        let (range, names) = match range {
            Some(r) => (
                format!("range:{r}\n"),
                "host;range;x-amz-content-sha256;x-amz-date",
            ),
            None => (String::new(), "host;x-amz-content-sha256;x-amz-date"),
        };
        let canon = format!(
            "GET\n{path}\n{query}\nhost:{}\n{range}x-amz-content-sha256:{EMPTY}\nx-amz-date:{}\n\n{names}\n{EMPTY}",
            self.host, self.now
        );
        let day = &self.now[..8];
        let scope = format!("{day}/{}/s3/aws4_request", self.region);
        let text = format!(
            "AWS4-HMAC-SHA256\n{}\n{scope}\n{}",
            self.now,
            hex.encode(&Sha256::digest(canon.as_bytes()))
        );
        let mut key = hmac(format!("AWS4{}", self.secret).as_bytes(), day.as_bytes());
        for part in [self.region, "s3", "aws4_request"] {
            key = hmac(&key, part.as_bytes());
        }
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={names}, Signature={}",
            self.user,
            hex.encode(&hmac(&key, text.as_bytes()))
        )
    }
}
