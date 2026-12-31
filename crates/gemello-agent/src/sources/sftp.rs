//! SFTP (version 3) spoken to a server through the `ssh` command: the keys,
//! known hosts and settings of the user apply, and no secret is handled
//! here but the password, if one was given.

use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};

use super::{Config, Each, EntryKind, Item, Store, changed, join};

/// Set for `ssh` to ask its password to this program, which answers with
/// the value (see `gemello`'s `main`).
pub const ASKPASS: &str = "GEMELLO_ASKPASS";

/// Folders being listed at once.
const FOLDERS: usize = 32;
/// Read requests on their way, and their size.
const READS: usize = 48;
const BLOCK: u64 = 32 * 1024;
/// No answer is longer.
const PACKET_MAX: usize = 1 << 20;

const INIT: u8 = 1;
const VERSION: u8 = 2;
const OPEN: u8 = 3;
const CLOSE: u8 = 4;
const READ: u8 = 5;
const LSTAT: u8 = 7;
const FSTAT: u8 = 8;
const OPENDIR: u8 = 11;
const READDIR: u8 = 12;
const REMOVE: u8 = 13;
const MKDIR: u8 = 14;
const RMDIR: u8 = 15;
const REALPATH: u8 = 16;
const RENAME: u8 = 18;
const STATUS: u8 = 101;
const HANDLE: u8 = 102;
const DATA: u8 = 103;
const NAME: u8 = 104;
const ATTRS: u8 = 105;
const EOF: u32 = 1;
const NO_SUCH_FILE: u32 = 2;

/// `sftp://user@host:port/folder`.
pub struct Address {
    user: String,
    host: String,
    port: Option<u16>,
    /// Absolute, or empty for the user's own folder.
    folder: String,
}

impl Address {
    pub fn parse(c: &Config) -> Result<Self> {
        let a = c.address.trim();
        let a = a
            .strip_prefix("sftp://")
            .or_else(|| a.strip_prefix("ssh://"))
            .unwrap_or(a);
        let (host, folder) = match a.find('/') {
            Some(i) => a.split_at(i),
            None => (a, ""),
        };
        let (user, host) = host.rsplit_once('@').unwrap_or(("", host));
        if user.contains(':') {
            bail!("the password has a field of its own");
        }
        let user = if c.user.is_empty() { user } else { &c.user };
        // [::1]:22, host:22, host
        let (host, port) = match host.strip_prefix('[').and_then(|h| h.split_once(']')) {
            Some((h, p)) => (h, p.strip_prefix(':')),
            None => match host.rsplit_once(':') {
                Some((h, p)) if !h.contains(':') => (h, Some(p)),
                _ => (host, None),
            },
        };
        let port = port.map(str::parse).transpose().context("invalid port")?;
        // They end up on a command line.
        let plain = |s: &str, more: &str| {
            !s.starts_with('-') && s.chars().all(|c| c.is_alphanumeric() || more.contains(c))
        };
        if host.is_empty() || !plain(host, ".-_:%") || !plain(user, ".-_@+") {
            bail!("this address is not valid");
        }
        let folder = folder.trim_end_matches('/');
        Ok(Self {
            user: user.into(),
            host: host.into(),
            port,
            folder: if folder.is_empty() && a.ends_with('/') {
                "/".into()
            } else {
                folder.into()
            },
        })
    }
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("sftp://")?;
        if !self.user.is_empty() {
            write!(f, "{}@", self.user)?;
        }
        if self.host.contains(':') {
            write!(f, "[{}]", self.host)?;
        } else {
            f.write_str(&self.host)?;
        }
        if let Some(p) = self.port {
            write!(f, ":{p}")?;
        }
        f.write_str(&self.folder)
    }
}

pub struct Sftp {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    /// What `ssh` complains about.
    said: Arc<Mutex<String>>,
    next: u32,
    root: Vec<u8>,
}

impl Drop for Sftp {
    fn drop(&mut self) {
        self.to = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Reads the fields of an answer.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.0.len() {
            bail!("the server gave an answer cut short");
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from(self.u32()?) << 32 | u64::from(self.u32()?))
    }
    fn string(&mut self) -> Result<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    /// Size, mode, modification time.
    fn attrs(&mut self) -> Result<(u64, Option<u32>, i64)> {
        let flags = self.u32()?;
        let size = if flags & 1 != 0 { self.u64()? } else { 0 };
        if flags & 2 != 0 {
            self.take(8)?;
        }
        let mode = if flags & 4 != 0 {
            Some(self.u32()?)
        } else {
            None
        };
        let mtime = if flags & 8 != 0 {
            self.u32()?;
            i64::from(self.u32()?)
        } else {
            0
        };
        if flags & 0x8000_0000 != 0 {
            for _ in 0..self.u32()? {
                self.string()?;
                self.string()?;
            }
        }
        Ok((size, mode, mtime * 1_000_000_000))
    }
}

struct Answer {
    kind: u8,
    id: u32,
    data: Vec<u8>,
}

impl Answer {
    /// An error, unless it is of the kind expected.
    fn expect(&self, kind: u8) -> Result<Fields<'_>> {
        if self.kind == kind {
            return Ok(Fields(&self.data));
        }
        if self.kind != STATUS {
            bail!("the server gave an unexpected answer ({})", self.kind);
        }
        self.refusal()
    }

    /// What a status other than "done" says.
    fn refusal<T>(&self) -> Result<T> {
        let mut f = Fields(&self.data);
        let code = f.u32()?;
        let text = f.string().map(String::from_utf8_lossy).unwrap_or_default();
        match code {
            2 => bail!("no such file or folder"),
            3 => bail!("access denied"),
            _ if text.is_empty() => bail!("error {code}"),
            _ => bail!("{text}"),
        }
    }
    fn is_eof(&self) -> bool {
        self.kind == STATUS && Fields(&self.data).u32().is_ok_and(|c| c == EOF)
    }
}

fn string(b: &[u8]) -> Vec<u8> {
    [&(b.len() as u32).to_be_bytes()[..], b].concat()
}

impl Sftp {
    pub fn connect(c: &Config) -> Result<Self> {
        let a = Address::parse(c)?;
        let mut cmd = Command::new("ssh");
        cmd.args(["-T", "-x", "-a", "-o", "ConnectTimeout=20"])
            .args([
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=4",
            ])
            .args([
                "-o",
                "ClearAllForwardings=yes",
                "-o",
                "PermitLocalCommand=no",
            ])
            // Known from now on; a server whose key changed is refused.
            .args(["-o", "StrictHostKeyChecking=accept-new"]);
        if c.password.is_empty() {
            cmd.args(["-o", "BatchMode=yes"]);
        } else {
            cmd.args(["-o", "NumberOfPasswordPrompts=1"])
                .args(["-o", "PubkeyAuthentication=no"])
                .args([
                    "-o",
                    "PreferredAuthentications=password,keyboard-interactive",
                ])
                .env("SSH_ASKPASS", std::env::current_exe()?)
                .env("SSH_ASKPASS_REQUIRE", "force")
                .env(ASKPASS, &c.password);
            if std::env::var_os("DISPLAY").is_none() {
                // Before OpenSSH 8.4, asked only with a display.
                cmd.env("DISPLAY", ":0");
            }
        }
        if let Some(p) = a.port {
            cmd.args(["-p", &p.to_string()]);
        }
        if !a.user.is_empty() {
            cmd.args(["-l", &a.user]);
        }
        cmd.args(["-s", "--", &a.host, "sftp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no window
        let mut child = cmd
            .spawn()
            .context("the ssh command (OpenSSH) is needed on this machine")?;
        let to = child.stdin.take();
        let from = child.stdout.take().context("no output")?;
        let err = child.stderr.take().context("no output")?;
        let said = Arc::new(Mutex::new(String::new()));
        let heard = said.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            for l in BufReader::new(err).lines().map_while(std::io::Result::ok) {
                let l = l.trim();
                if !l.is_empty() && !l.starts_with("Warning: Permanently added") {
                    let mut h = heard.lock().unwrap_or_else(|e| e.into_inner());
                    *h = l.chars().take(300).collect();
                }
            }
        });
        let mut s = Self {
            child,
            to,
            from: BufReader::with_capacity(256 * 1024, from),
            said,
            next: 0,
            root: Vec::new(),
        };
        s.write(&[&5u32.to_be_bytes()[..], &[INIT], &3u32.to_be_bytes()].concat())?;
        let (kind, _) = s.packet()?;
        if kind != VERSION {
            bail!("this server does not speak SFTP");
        }
        let folder = if a.folder.is_empty() { "." } else { &a.folder };
        let id = s.send(REALPATH, &string(folder.as_bytes()))?;
        let r = s.answer(id)?;
        let mut f = r.expect(NAME)?;
        f.u32()?;
        s.root = f.string()?.to_vec();
        Ok(s)
    }

    fn write(&mut self, b: &[u8]) -> Result<()> {
        let to = self.to.as_mut().context("closed")?;
        if to.write_all(b).and_then(|()| to.flush()).is_err() {
            return Err(self.ended());
        }
        Ok(())
    }

    /// Why the connection ended.
    fn ended(&mut self) -> anyhow::Error {
        self.to = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Its last words are read by a thread.
        for _ in 0..20 {
            let s = self.said.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if !s.is_empty() {
                return anyhow::anyhow!("ssh: {}", s.trim_start_matches("ssh: "));
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        anyhow::anyhow!("the connection was closed")
    }

    fn send(&mut self, kind: u8, body: &[u8]) -> Result<u32> {
        self.next = self.next.wrapping_add(1);
        let id = self.next;
        let len = 5 + body.len() as u32;
        self.write(&[&len.to_be_bytes()[..], &[kind], &id.to_be_bytes(), body].concat())?;
        Ok(id)
    }

    fn packet(&mut self) -> Result<(u8, Vec<u8>)> {
        let mut len = [0; 4];
        if self.from.read_exact(&mut len).is_err() {
            return Err(self.ended());
        }
        let len = u32::from_be_bytes(len) as usize;
        if !(1..=PACKET_MAX).contains(&len) {
            bail!("this server does not speak SFTP");
        }
        let mut b = vec![0; len];
        if self.from.read_exact(&mut b).is_err() {
            return Err(self.ended());
        }
        let kind = b.remove(0);
        Ok((kind, b))
    }

    /// The next answer, whatever it answers to.
    fn any(&mut self) -> Result<Answer> {
        let (kind, mut data) = self.packet()?;
        let id = Fields(&data).u32()?;
        data.drain(..4);
        Ok(Answer { kind, id, data })
    }

    fn answer(&mut self, id: u32) -> Result<Answer> {
        let a = self.any()?;
        if a.id != id {
            bail!("the server answered something else");
        }
        Ok(a)
    }

    /// A request answered by yes or no.
    fn order(&mut self, kind: u8, body: &[u8]) -> Result<()> {
        let id = self.send(kind, body)?;
        let a = self.answer(id)?;
        if a.kind == STATUS && Fields(&a.data).u32()? == 0 {
            return Ok(());
        }
        if a.kind != STATUS {
            bail!("the server gave an unexpected answer ({})", a.kind);
        }
        a.refusal()
    }

    fn full(&self, path: &[u8]) -> Vec<u8> {
        if path.is_empty() {
            self.root.clone()
        } else if self.root.ends_with(b"/") {
            [&self.root[..], path].concat()
        } else {
            join(&self.root, path)
        }
    }
}

enum Step {
    Open,
    Read(Vec<u8>, Vec<Item>),
    Close,
}

impl Store for Sftp {
    fn walk(&mut self, each: Each) -> Result<()> {
        let mut queue = VecDeque::from([Vec::new()]);
        let mut busy: HashMap<u32, (Vec<u8>, Step)> = HashMap::new();
        let mut first = true;
        while !queue.is_empty() || !busy.is_empty() {
            while busy.len() < FOLDERS
                && let Some(dir) = queue.pop_front()
            {
                let id = self.send(OPENDIR, &string(&self.full(&dir)))?;
                busy.insert(id, (dir, Step::Open));
            }
            let a = self.any()?;
            let Some((dir, step)) = busy.remove(&a.id) else {
                bail!("the server answered something else");
            };
            let mut found = None;
            match step {
                Step::Open => match a.expect(HANDLE).and_then(|mut f| f.string()) {
                    Ok(h) => {
                        let id = self.send(READDIR, &string(h))?;
                        busy.insert(id, (dir, Step::Read(h.to_vec(), Vec::new())));
                        continue;
                    }
                    Err(e) => found = Some(Err(e)),
                },
                Step::Read(h, mut items) => {
                    let r = if a.is_eof() {
                        Ok(false)
                    } else {
                        a.expect(NAME)
                            .and_then(|f| names(f, &mut items))
                            .map(|()| true)
                    };
                    if let Ok(true) = r {
                        let id = self.send(READDIR, &string(&h))?;
                        busy.insert(id, (dir, Step::Read(h, items)));
                        continue;
                    }
                    let id = self.send(CLOSE, &string(&h))?;
                    busy.insert(id, (Vec::new(), Step::Close));
                    found = Some(r.map(|_| items));
                }
                Step::Close => {}
            }
            let Some(found) = found else { continue };
            if std::mem::take(&mut first) && found.is_err() {
                return found.map(|_| ());
            }
            if let Ok(items) = &found {
                queue.extend(
                    items
                        .iter()
                        .filter(|i| i.kind == EntryKind::Dir)
                        .map(|i| join(&dir, &i.name)),
                );
            }
            if !each(&dir, found) {
                return Ok(());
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
        let mut open = string(&self.full(path));
        open.extend(1u32.to_be_bytes()); // to read
        open.extend(0u32.to_be_bytes());
        let id = self.send(OPEN, &open)?;
        let h = string(self.answer(id)?.expect(HANDLE)?.string()?);
        let id = self.send(FSTAT, &h)?;
        if self.answer(id)?.expect(ATTRS)?.attrs()?.0 != size {
            let id = self.send(CLOSE, &h)?;
            self.answer(id)?;
            return Err(changed());
        }
        let end = offset + len;
        let mut ask = offset;
        // Blocks asked for, in order: where, how long, what came.
        let mut blocks: VecDeque<(u64, u64, Vec<u8>)> = VecDeque::new();
        let mut sent: HashMap<u32, u64> = HashMap::new();
        let mut result = Ok(());
        let mut on = true;
        while on && result.is_ok() && (ask < end || !blocks.is_empty()) {
            while sent.len() < READS && blocks.len() < 2 * READS && ask < end {
                let n = BLOCK.min(end - ask);
                let id = self.send(READ, &request(&h, ask, n))?;
                sent.insert(id, ask);
                blocks.push_back((ask, n, Vec::new()));
                ask += n;
            }
            let a = self.any()?;
            let Some(at) = sent.remove(&a.id) else {
                bail!("the server answered something else");
            };
            let Some(b) = blocks.iter_mut().find(|b| b.0 == at) else {
                bail!("the server answered something else");
            };
            if a.is_eof() {
                result = Err(changed());
                break;
            }
            match a.expect(DATA).and_then(|mut f| f.string()) {
                Ok(d) if !d.is_empty() && (b.2.len() + d.len()) as u64 <= b.1 => {
                    b.2.extend_from_slice(d);
                }
                Ok(_) => result = Err(changed()),
                Err(e) => result = Err(e),
            }
            let had = b.2.len() as u64;
            // A server may give less than asked for.
            if result.is_ok() && had < b.1 {
                let rest = request(&h, at + had, b.1 - had);
                let id = self.send(READ, &rest)?;
                sent.insert(id, at);
            }
            while let Some((_, n, d)) = blocks.front()
                && d.len() as u64 == *n
            {
                on = on && each(d);
                blocks.pop_front();
            }
        }
        // What was asked for still comes.
        while !sent.is_empty() {
            let a = self.any()?;
            sent.remove(&a.id);
        }
        let id = self.send(CLOSE, &h)?;
        self.answer(id)?;
        result
    }

    fn list(&mut self, dir: &[u8]) -> Result<Vec<Item>> {
        let id = self.send(OPENDIR, &string(&self.full(dir)))?;
        let h = string(self.answer(id)?.expect(HANDLE)?.string()?);
        let mut items = Vec::new();
        let r = loop {
            let id = self.send(READDIR, &h)?;
            let a = self.answer(id)?;
            if a.is_eof() {
                break Ok(());
            }
            if let Err(e) = a.expect(NAME).and_then(|f| names(f, &mut items)) {
                break Err(e);
            }
        };
        let id = self.send(CLOSE, &h)?;
        self.answer(id)?;
        r.map(|()| items)
    }

    fn stat(&mut self, path: &[u8]) -> Result<Option<Item>> {
        let id = self.send(LSTAT, &string(&self.full(path)))?;
        let a = self.answer(id)?;
        if a.kind == STATUS && Fields(&a.data).u32()? == NO_SUCH_FILE {
            return Ok(None);
        }
        let (size, mode, mtime) = a.expect(ATTRS)?.attrs()?;
        let kind = match mode.map(|m| m & 0o170_000) {
            Some(0o100_000) => EntryKind::File,
            Some(0o040_000) => EntryKind::Dir,
            Some(0o120_000) => EntryKind::Symlink,
            _ => bail!("the server does not say what this is"),
        };
        Ok(Some(Item {
            name: path
                .rsplit(|b| *b == b'/')
                .next()
                .unwrap_or_default()
                .to_vec(),
            kind,
            size: if kind == EntryKind::File { size } else { 0 },
            mtime,
            md5: None,
        }))
    }

    fn mkdir(&mut self, path: &[u8]) -> Result<()> {
        let body = [string(&self.full(path)), 0u32.to_be_bytes().to_vec()].concat();
        self.order(MKDIR, &body)
    }

    /// Version 3 of the protocol refuses to replace a file.
    fn rename(&mut self, from: &[u8], to: &[u8], _is_dir: bool) -> Result<()> {
        let body = [string(&self.full(from)), string(&self.full(to))].concat();
        self.order(RENAME, &body)
    }

    fn remove(&mut self, path: &[u8], is_dir: bool) -> Result<()> {
        let kind = if is_dir { RMDIR } else { REMOVE };
        self.order(kind, &string(&self.full(path)))
    }
}

fn request(handle: &[u8], at: u64, n: u64) -> Vec<u8> {
    [handle, &at.to_be_bytes(), &(n as u32).to_be_bytes()].concat()
}

fn names(mut f: Fields, items: &mut Vec<Item>) -> Result<()> {
    for _ in 0..f.u32()? {
        let name = f.string()?.to_vec();
        let long = f.string()?;
        let (size, mode, mtime) = f.attrs()?;
        if name == b"." || name == b".." {
            continue;
        }
        let kind = match (mode.map(|m| m & 0o170_000), long.first()) {
            (Some(0o100_000), _) | (None | Some(0), Some(b'-')) => EntryKind::File,
            (Some(0o040_000), _) | (None | Some(0), Some(b'd')) => EntryKind::Dir,
            (Some(0o120_000), _) | (None | Some(0), Some(b'l')) => EntryKind::Symlink,
            _ => continue, // sockets, devices
        };
        items.push(Item {
            name,
            size: if kind == EntryKind::File { size } else { 0 },
            kind,
            mtime,
            md5: None,
        });
    }
    Ok(())
}
