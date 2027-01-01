//! The small ffmpeg carried in the program (see `deploy/ffmpeg/build.sh`).
//!
//! It reads files of any origin: it runs with nothing but the file, already
//! open, and a pipe. It knows no other way to reach anything (no files, no
//! network compiled in), gets no environment, and loses the rights of the
//! administrator, which Gemello has on a NAS.

use std::ffi::{CString, c_char};
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::OnceLock;

static BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ffmpeg"));

/// An account without any right (`nobody`), which needs no name.
const NOBODY: u32 = 65534;
/// Memory one may ask for: a 4K picture takes some 300 MiB.
const MEMORY: u64 = 1536 << 20;
const SECONDS: u64 = 90;

/// The program in memory: nothing to install, nor to clean up.
fn program() -> Option<&'static File> {
    static P: OnceLock<Option<File>> = OnceLock::new();
    P.get_or_init(|| {
        const MFD_EXEC: u32 = 0x10;
        let make = |flags: u32| {
            let fd = unsafe { libc::memfd_create(c"ffmpeg".as_ptr(), flags) };
            (fd >= 0).then(|| unsafe { File::from_raw_fd(fd) })
        };
        let flags = libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING;
        // Linux before 6.3 does not know MFD_EXEC.
        let mut f = make(flags | MFD_EXEC).or_else(|| make(flags))?;
        f.write_all(BYTES).ok()?;
        let seals =
            libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
        (unsafe { libc::fcntl(f.as_raw_fd(), libc::F_ADD_SEALS, seals) } == 0).then_some(f)
    })
    .as_ref()
}

/// Arguments ready before the fork: nothing may be allocated after it.
struct Args {
    _own: Vec<CString>,
    /// The program, by name.
    path: CString,
    argv: Vec<*const c_char>,
}
// The pointers lead to `_own`, which never changes.
unsafe impl Send for Args {}
unsafe impl Sync for Args {}

/// Runs it with `args`, its input being the standard one (`-fd 0 -i fd:`).
/// Arguments are not added to the command afterwards.
pub fn command(args: &[&str]) -> Option<Command> {
    let program = program()?.as_raw_fd();
    let own: Vec<CString> = std::iter::once(&"ffmpeg")
        .chain(args)
        .map(|a| CString::new(*a).ok())
        .collect::<Option<_>>()?;
    let argv = own
        .iter()
        .map(|a| a.as_ptr())
        .chain([std::ptr::null()])
        .collect();
    let path = CString::new(format!("/proc/self/fd/{program}")).ok()?;
    let args = Args {
        _own: own,
        path,
        argv,
    };
    let mut cmd = Command::new("ffmpeg");
    let start = move || -> std::io::Result<()> {
        let args = &args;
        let check = |r: i64| {
            if r == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            }
        };
        let env: [*const c_char; 1] = [std::ptr::null()];
        // SAFETY: system calls only, on memory made before the fork.
        unsafe {
            for (what, most) in [
                (libc::RLIMIT_AS, MEMORY),
                (libc::RLIMIT_CPU, SECONDS),
                (libc::RLIMIT_FSIZE, 0),
                (libc::RLIMIT_CORE, 0),
            ] {
                let l = libc::rlimit {
                    rlim_cur: most as _,
                    rlim_max: most as _,
                };
                check(libc::setrlimit(what, &l).into())?;
            }
            if libc::geteuid() == 0 {
                check(libc::setgroups(0, std::ptr::null()).into())?;
                check(libc::setresgid(NOBODY, NOBODY, NOBODY).into())?;
                check(libc::setresuid(NOBODY, NOBODY, NOBODY).into())?;
            }
            check(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0).into())?;
            libc::syscall(
                libc::SYS_execveat,
                program,
                c"".as_ptr(),
                args.argv.as_ptr(),
                env.as_ptr(),
                libc::AT_EMPTY_PATH,
            );
            // Some Linux 5.10 refuse it without a name (ENOENT).
            libc::execve(args.path.as_ptr(), args.argv.as_ptr(), env.as_ptr());
        }
        Err(std::io::Error::last_os_error())
    };
    // Takes the place of the program named above.
    unsafe { cmd.pre_exec(start) };
    Some(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn runs_and_reaches_nothing_else() {
        let out = command(&["-hide_banner", "-protocols"])
            .unwrap()
            .output()
            .unwrap();
        assert!(out.status.success());
        let said = String::from_utf8_lossy(&out.stdout);
        let words: std::collections::BTreeSet<&str> = said
            .lines()
            .filter(|l| !l.ends_with(':'))
            .map(str::trim)
            .collect();
        assert_eq!(words.into_iter().collect::<Vec<_>>(), ["fd", "pipe"]);
        // Another file cannot be named.
        let out = command(&["-v", "error", "-i", "/etc/passwd"])
            .unwrap()
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(said.contains("Protocol not found"), "{said}");
    }
}
