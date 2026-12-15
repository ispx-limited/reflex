//! The one way the agent runs a program: from an argument list, executed
//! directly (no shell), with an empty environment, stdin closed, at the
//! lowest priority, killed at a timeout, and its output read up to a cap
//! (docs/packs.md, section 4). The only caller is a pack's runner, with
//! the pack's own lines.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where a program named without a path is looked for, in order. The
/// child's environment is empty, so there is no PATH to search.
const DIRS: [&str; 4] = ["/usr/sbin", "/usr/bin", "/sbin", "/bin"];

/// The program's full path: as given when it has a `/`, else the first of
/// `DIRS` that holds it.
pub fn resolve(program: &str) -> Option<String> {
    if program.contains('/') {
        return std::path::Path::new(program)
            .exists()
            .then(|| program.to_string());
    }
    DIRS.iter()
        .map(|d| format!("{d}/{program}"))
        .find(|p| std::path::Path::new(p).exists())
}

/// What one command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// The exit status, `None` when it was killed or did not start.
    pub exit: Option<i32>,
    pub ms: u32,
    pub stdout: String,
    /// Output was longer than `MAX_OUTPUT`.
    pub truncated: bool,
}

/// Runs `program` with `args`, for at most `timeout`, keeping at most
/// `max_output` bytes of what it prints; the rest is read and dropped so
/// the program is never blocked on a full pipe.
pub fn run(program: &str, args: &[&str], timeout: Duration, max_output: usize) -> Output {
    let start = Instant::now();
    let failed = |start: Instant| Output {
        exit: None,
        ms: start.elapsed().as_millis() as u32,
        stdout: String::new(),
        truncated: false,
    };
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY: setpriority is async-signal-safe, the only kind of call
    // allowed between fork and exec.
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            libc::setpriority(libc::PRIO_PROCESS, 0, 19);
            Ok(())
        });
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return failed(start),
    };
    let mut out = child.stdout.take().expect("piped");
    let reader = std::thread::Builder::new()
        .name("wifi-read".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            let mut kept = Vec::new();
            let mut buf = [0u8; 8192];
            let mut truncated = false;
            loop {
                match out.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let room = max_output.saturating_sub(kept.len());
                        kept.extend_from_slice(&buf[..n.min(room)]);
                        truncated |= n > room;
                    }
                }
            }
            (kept, truncated)
        });
    let exit = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let (kept, truncated) = reader.ok().and_then(|h| h.join().ok()).unwrap_or_default();
    Output {
        exit,
        ms: start.elapsed().as_millis() as u32,
        stdout: String::from_utf8_lossy(&kept).into_owned(),
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Duration = Duration::from_secs(5);

    #[test]
    fn a_bare_name_is_looked_for_in_the_usual_places() {
        assert_eq!(
            resolve("sh").as_deref().map(|p| p.ends_with("/sh")),
            Some(true)
        );
        assert_eq!(resolve("no-such-tool-here"), None);
    }

    #[test]
    fn runs_without_a_shell() {
        // A shell would expand this; exec passes it as one argument.
        let o = run("/bin/echo", &["$(id); x"], T, 1024);
        assert_eq!(o.exit, Some(0));
        assert_eq!(o.stdout, "$(id); x\n");
    }

    #[test]
    fn the_environment_is_empty() {
        let o = run("/usr/bin/env", &[], T, 1024);
        assert_eq!(o.exit, Some(0));
        assert_eq!(o.stdout, "");
    }

    #[test]
    fn a_missing_program_is_a_failure_not_a_panic() {
        assert_eq!(run("/nonexistent/wl", &[], T, 1024).exit, None);
    }

    #[test]
    fn a_slow_command_is_killed_at_the_timeout() {
        let o = run("/bin/sleep", &["30"], Duration::from_secs(1), 1024);
        assert_eq!(o.exit, None);
        assert!(o.ms < 2_000);
    }

    #[test]
    fn output_past_the_cap_is_dropped_and_flagged() {
        let o = run("/usr/bin/head", &["-c", "300000", "/dev/zero"], T, 65_536);
        assert!(o.truncated);
        assert_eq!(o.stdout.len(), 65_536);
    }
}
