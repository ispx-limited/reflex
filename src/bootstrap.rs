//! The collector's URL from a local command, for gateways that hand an
//! app its settings through the firmware rather than through USP.
//!
//! On a gateway managed over TR-069 with no USP Broker, the ACS cannot
//! reach the agent, but the firmware often gives a container a client
//! for its own data model. The ACS writes a per-device collector URL,
//! credentials in its userinfo, into a parameter the firmware exposes;
//! the configured command reads it back. The agent asks once per window,
//! so a URL the ACS changes or rotates applies within one.
//!
//! This is the one place the agent runs another program, and only the
//! configuration file can name it: the key is outside the data model, so
//! no Controller can set a command remotely.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long the command may take. It runs on the window loop.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Runs `argv` and returns the URL it printed, `None` when it printed
/// none or failed. Output is a bare URL, or a line holding a JSON object
/// with one string member (`{"URL":"https://..."}`), which is how
/// firmware data-model clients print a value.
pub fn collector_url(argv: &[String]) -> Option<String> {
    let (program, args) = argv.split_first()?;
    // The same clean environment a pack's commands get: nothing of
    // reflex's own leaks into a program the configuration file names.
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| eprintln!("reflex: bootstrap: {program}: {e}"))
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("reflex: bootstrap: {program} did not finish");
                return None;
            }
        }
    }
    let mut out = String::new();
    child
        .stdout
        .take()?
        .take(64 * 1024)
        .read_to_string(&mut out)
        .ok()?;
    extract(&out)
}

/// The URL in a command's output.
pub fn extract(out: &str) -> Option<String> {
    for line in out.lines().map(str::trim) {
        if line.starts_with("http://") || line.starts_with("https://") {
            return Some(line.to_string());
        }
        if let Ok(serde_json::Value::Object(o)) = serde_json::from_str(line) {
            if let Some(serde_json::Value::String(v)) = o.values().next() {
                if o.len() == 1 && (v.starts_with("http://") || v.starts_with("https://")) {
                    return Some(v.clone());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_bare_and_json_urls() {
        assert_eq!(
            extract("https://c.example/r\n").as_deref(),
            Some("https://c.example/r")
        );
        let cli = "XPATH Device/App/Agent/URL \n[RESULT] \tJSON value :\n{\"URL\":\"https://d1:pw@c.example/r\"}\n";
        assert_eq!(extract(cli).as_deref(), Some("https://d1:pw@c.example/r"));
        assert_eq!(
            extract("{\"URL\":\"\"}\n"),
            None,
            "an empty value is no collector"
        );
        assert_eq!(extract("{\"a\":\"http://x\",\"b\":\"http://y\"}"), None);
        assert_eq!(extract("[RESULT] JSON error : UNKNOWN_PATH\n"), None);
    }

    #[test]
    fn runs_a_command_and_survives_a_missing_one() {
        let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            collector_url(&argv(&["/bin/sh", "-c", "echo '{\"URL\":\"http://h/r\"}'"])).as_deref(),
            Some("http://h/r")
        );
        assert_eq!(
            collector_url(&argv(&["/nonexistent/reflex-bootstrap"])),
            None
        );
        assert_eq!(collector_url(&argv(&["/bin/sh", "-c", "exit 3"])), None);
        assert_eq!(collector_url(&[]), None);
    }
}
