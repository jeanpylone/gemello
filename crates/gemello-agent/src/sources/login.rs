//! Signing in over HTTP: `Basic`, or `Digest` (RFC 7616) for the servers that
//! only take that one.

use md5::Md5;
use sha2::{Digest, Sha256};

/// What a server asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Challenge {
    realm: String,
    nonce: String,
    opaque: Option<String>,
    /// As it was given, if it was.
    algorithm: Option<String>,
    sha: bool,
    session: bool,
    qop: bool,
}

/// `name=value` or `name="value"`, separated by commas.
fn fields(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some((name, r)) = rest.split_once('=') {
        let name = name.trim_matches([',', ' ', '\t']).to_ascii_lowercase();
        let r = r.trim_start();
        let mut value = String::new();
        if let Some(q) = r.strip_prefix('"') {
            let mut end = q.len();
            let mut chars = q.char_indices();
            while let Some((i, c)) = chars.next() {
                match c {
                    '\\' => value.extend(chars.next().map(|(_, c)| c)),
                    '"' => {
                        end = i + 1;
                        break;
                    }
                    c => value.push(c),
                }
            }
            rest = &q[end..];
        } else {
            let (v, r) = r.split_once(',').unwrap_or((r, ""));
            value.push_str(v.trim());
            rest = r;
        }
        out.push((name, value));
    }
    out
}

impl Challenge {
    /// From a `WWW-Authenticate` header; `None` if it is not a `Digest` one,
    /// or of a kind not known here.
    pub fn parse(header: &str) -> Option<Self> {
        // Several can be in one header: `Basic realm="x", Digest realm=…`.
        let at = header.to_ascii_lowercase().find("digest ")?;
        let f = fields(&header[at + 7..]);
        let get = |n: &str| f.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
        let algorithm = get("algorithm");
        let (sha, session) = match algorithm.as_deref().map(str::to_ascii_uppercase).as_deref() {
            None | Some("MD5") => (false, false),
            Some("MD5-SESS") => (false, true),
            Some("SHA-256") => (true, false),
            Some("SHA-256-SESS") => (true, true),
            _ => return None,
        };
        let qop = match get("qop") {
            None => false,
            Some(q) if q.split(',').any(|q| q.trim() == "auth") => true,
            _ => return None,
        };
        Some(Self {
            realm: get("realm")?,
            nonce: get("nonce")?,
            opaque: get("opaque"),
            algorithm,
            sha,
            session,
            qop,
        })
    }

    fn hash(&self, s: &str) -> String {
        if self.sha {
            data_encoding::HEXLOWER.encode(&Sha256::digest(s))
        } else {
            data_encoding::HEXLOWER.encode(&Md5::digest(s))
        }
    }

    /// The `Authorization` of a request; `count` goes up at each one,
    /// `cnonce` is random.
    pub fn answer(
        &self,
        (user, password): (&str, &str),
        (method, uri): (&str, &str),
        count: u32,
        cnonce: &str,
    ) -> String {
        let (realm, nonce) = (&self.realm, &self.nonce);
        let mut a1 = self.hash(&format!("{user}:{realm}:{password}"));
        if self.session {
            a1 = self.hash(&format!("{a1}:{nonce}:{cnonce}"));
        }
        let a2 = self.hash(&format!("{method}:{uri}"));
        let response = if self.qop {
            self.hash(&format!("{a1}:{nonce}:{count:08x}:{cnonce}:auth:{a2}"))
        } else {
            self.hash(&format!("{a1}:{nonce}:{a2}"))
        };
        let quoted = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let mut out = format!(
            "Digest username=\"{}\", realm=\"{}\", nonce=\"{}\", uri=\"{uri}\", response=\"{response}\"",
            quoted(user),
            quoted(realm),
            quoted(nonce)
        );
        if let Some(a) = &self.algorithm {
            out.push_str(&format!(", algorithm={a}"));
        }
        if self.qop {
            out.push_str(&format!(", qop=auth, nc={count:08x}"));
        }
        if self.qop || self.session {
            out.push_str(&format!(", cnonce=\"{cnonce}\""));
        }
        if let Some(o) = &self.opaque {
            out.push_str(&format!(", opaque=\"{}\"", quoted(o)));
        }
        out
    }
}
