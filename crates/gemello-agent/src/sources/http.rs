//! What WebDAV and S3 share: addresses, requests, a small XML reader, dates.

use std::io::Read;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use ureq::http::{Response, Uri};

use super::{changed, tls};

/// Long files are asked for in parts: each has to come in a limited time.
const PART: u64 = 64 << 20;

/// `https://host:port/folder`.
pub struct Base {
    scheme: String,
    /// With the port, if one was given.
    pub authority: String,
    /// Decoded, without `/` at the ends.
    pub path: Vec<u8>,
}

impl Base {
    pub fn parse(address: &str) -> Result<Self> {
        let a = address.trim();
        let a = if a.contains("://") {
            a.to_string()
        } else {
            format!("https://{a}")
        };
        // Typed by hand: spaces and accents are welcome.
        let a = encode(a.as_bytes(), b"/:%?#[]@");
        let u: Uri = a.parse().context("this address is not valid")?;
        let scheme = u.scheme_str().unwrap_or_default().to_string();
        let authority = u.authority().map(ToString::to_string).unwrap_or_default();
        if !matches!(scheme.as_str(), "http" | "https") || authority.is_empty() {
            bail!("this address is not valid");
        }
        if authority.contains('@') {
            bail!("the user and password have fields of their own");
        }
        Ok(Self {
            scheme,
            authority,
            path: trim(&decode(u.path().as_bytes())).to_vec(),
        })
    }

    pub fn url(&self, path: &[u8]) -> String {
        format!(
            "{}://{}/{}",
            self.scheme,
            self.authority,
            encode(path, b"/")
        )
    }
}

impl std::fmt::Display for Base {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let path = String::from_utf8_lossy(&self.path);
        write!(f, "{}://{}/{path}", self.scheme, self.authority)
    }
}

fn trim(mut p: &[u8]) -> &[u8] {
    while let Some(q) = p.strip_prefix(b"/") {
        p = q;
    }
    while let Some(q) = p.strip_suffix(b"/") {
        p = q;
    }
    p
}

/// Percent encoding, but for letters, digits, `-._~` and `keep`.
pub fn encode(b: &[u8], keep: &[u8]) -> String {
    let mut out = String::with_capacity(b.len());
    for &c in b {
        if c.is_ascii_alphanumeric() || b"-._~".contains(&c) || keep.contains(&c) {
            out.push(char::from(c));
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

pub fn decode(b: &[u8]) -> Vec<u8> {
    let hex = |c: Option<&u8>| c.and_then(|c| char::from(*c).to_digit(16));
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match (b[i], hex(b.get(i + 1)), hex(b.get(i + 2))) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Because of the certificate?
pub fn untrusted(e: &anyhow::Error) -> bool {
    e.chain().any(|e| {
        matches!(
            e.downcast_ref::<rustls::Error>(),
            Some(rustls::Error::InvalidCertificate(_))
        )
    }) || format!("{e:#}").contains("invalid peer certificate")
}

/// The digest of the certificate a server shows; nothing is sent to it.
pub fn certificate(base: &Base) -> Option<String> {
    let look = tls::Pinned::new(None).ok()?;
    let seen = look.seen.clone();
    let _ = with(look).get(base.url(b"")).call();
    let print = *seen.lock().unwrap_or_else(|e| e.into_inner());
    print.map(|p| data_encoding::HEXLOWER.encode(&p))
}

/// Accepts one certificate only.
fn with(pinned: tls::Pinned) -> ureq::Agent {
    use ureq::unversioned::resolver::DefaultResolver;
    use ureq::unversioned::transport::{Connector, TcpConnector};
    let connector = ().chain(TcpConnector::default()).chain(pinned);
    ureq::Agent::with_parts(config(), connector, DefaultResolver::default())
}

/// `print`: of the certificate accepted by the user, if there is one.
pub fn agent(print: Option<&str>) -> Result<ureq::Agent> {
    let Some(p) = print else {
        return Ok(config().new_agent());
    };
    let p = data_encoding::HEXLOWER_PERMISSIVE
        .decode(p.as_bytes())
        .ok()
        .and_then(|p| p.try_into().ok())
        .context("this is not the digest of a certificate")?;
    Ok(with(tls::Pinned::new(Some(p))?))
}

// `ring`, as everywhere else (see gemello_proto::tls::provider).
#[allow(deprecated)]
fn config() -> ureq::config::Config {
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(provider)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .timeout_recv_body(Some(Duration::from_secs(900)))
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .user_agent("gemello")
        .build()
}

pub type Reply = Response<ureq::Body>;

/// What went wrong, for a person.
pub fn refused(r: &mut Reply, what: &str) -> anyhow::Error {
    let code = r.status().as_u16();
    match code {
        401 => anyhow::anyhow!("{what}: user or password refused"),
        403 => anyhow::anyhow!("{what}: access denied"),
        404 => anyhow::anyhow!("{what}: not found"),
        _ => anyhow::anyhow!("{what}: the server answered {}", r.status()),
    }
}

/// A whole answer, as text.
pub fn text(r: &mut Reply) -> Result<String> {
    let b = r.body_mut().with_config().limit(1 << 30).read_to_vec()?;
    Ok(String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

/// Reads part of a file of `size` bytes; `ask` gets a `Range` of it.
pub fn read(
    ask: &dyn Fn(&str) -> Result<Reply>,
    (offset, len, size): (u64, u64, u64),
    each: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<()> {
    let end = offset + len;
    let mut at = offset;
    let mut buf = vec![0; 128 * 1024];
    while at < end {
        let to = end.min(at + PART);
        let mut r = ask(&format!("bytes={at}-{}", to - 1))?;
        let header = |n: &str| r.headers().get(n).and_then(|v| v.to_str().ok());
        let (total, mut skip) = match r.status().as_u16() {
            206 => (
                header("content-range")
                    .and_then(|v| v.rsplit_once('/'))
                    .and_then(|(_, n)| n.parse().ok()),
                0,
            ),
            // Ranges are not known there: from the start.
            200 => (header("content-length").and_then(|v| v.parse().ok()), at),
            416 => return Err(changed()),
            _ => return Err(refused(&mut r, "reading")),
        };
        if total.is_some_and(|t: u64| t != size) {
            return Err(changed());
        }
        let mut body = r.body_mut().with_config().limit(u64::MAX).reader();
        while at < to {
            let n = body.read(&mut buf)?;
            if n == 0 {
                return Err(changed());
            }
            let from = skip.min(n as u64) as usize;
            skip -= from as u64;
            let got = &buf[from..n];
            let got = &got[..got.len().min((to - at) as usize)];
            at += got.len() as u64;
            if !got.is_empty() && !each(got) {
                return Ok(());
            }
        }
    }
    Ok(())
}

pub enum Xml<'a> {
    /// The name, without its namespace.
    Open(&'a str),
    Close(&'a str),
    Text(String),
}

/// Goes through the tags and texts of a document. Attributes are not needed.
pub fn xml<'a>(mut s: &'a str, f: &mut dyn FnMut(Xml<'a>)) {
    let local = |n: &'a str| n.rsplit(':').next().unwrap_or(n);
    while let Some(i) = s.find('<') {
        if i > 0 {
            f(Xml::Text(unescape(&s[..i])));
        }
        s = &s[i..];
        let skip = |s: &'a str, open: &str, end: &str| -> Option<(&'a str, &'a str)> {
            s.strip_prefix(open)
                .map(|r| r.split_once(end).unwrap_or((r, "")))
        };
        if let Some((_, rest)) = skip(s, "<!--", "-->") {
            s = rest;
        } else if let Some((text, rest)) = skip(s, "<![CDATA[", "]]>") {
            f(Xml::Text(text.into()));
            s = rest;
        } else if let Some((_, rest)) = skip(s, "<?", "?>") {
            s = rest;
        } else {
            // `>` may be in the value of an attribute.
            let mut quote = None;
            let end = s.char_indices().find(|&(_, c)| {
                match quote {
                    Some(q) if c == q => quote = None,
                    Some(_) => {}
                    None if c == '"' || c == '\'' => quote = Some(c),
                    None => return c == '>',
                }
                false
            });
            let Some((end, _)) = end else { return };
            let tag = &s[1..end];
            s = &s[end + 1..];
            if let Some(n) = tag.strip_prefix('/') {
                f(Xml::Close(local(n.trim())));
            } else if !tag.starts_with('!') {
                let name = tag.trim_end_matches('/');
                let name = local(name.split_whitespace().next().unwrap_or_default());
                f(Xml::Open(name));
                if tag.ends_with('/') {
                    f(Xml::Close(name));
                }
            }
        }
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e < 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let c = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name
                .strip_prefix("#x")
                .map(|h| u32::from_str_radix(h, 16))
                .or_else(|| name.strip_prefix('#').map(str::parse))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Nanoseconds since 1970 of `Sun, 06 Nov 1994 08:49:37 GMT` or
/// `2009-10-12T17:50:30.000Z`; 0 when it cannot be read.
pub fn date(s: &str) -> i64 {
    const MONTHS: &str = "JanFebMarAprMayJunJulAugSepOctNovDec";
    let clock = |t: &str| -> Option<i64> {
        let mut p = t.splitn(3, ':').map(|n| n.get(..2)?.parse::<i64>().ok());
        Some(p.next()?? * 3600 + p.next()?? * 60 + p.next()??)
    };
    let parse = || -> Option<i64> {
        let s = s.trim();
        let (y, m, d, t) = if let Some((_, r)) = s.split_once(", ") {
            let mut p = r.split_whitespace();
            let d: i64 = p.next()?.parse().ok()?;
            let m = MONTHS.find(p.next()?)? as i64 / 3 + 1;
            (p.next()?.parse().ok()?, m, d, clock(p.next()?)?)
        } else {
            let (day, t) = s.split_once('T')?;
            let mut p = day.split('-').map(|n| n.parse::<i64>().ok());
            (p.next()??, p.next()??, p.next()??, clock(t)?)
        };
        // Days since 1970 (Howard Hinnant's algorithm).
        let y: i64 = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
        (days * 86400 + t).checked_mul(1_000_000_000)
    };
    parse().unwrap_or(0)
}
