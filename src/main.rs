//! reflex: a QoE agent for broadband gateways.
//!
//! It probes latency, loss and DNS from inside the gateway, aggregates per
//! window, and reports. It runs as one native process in whatever the
//! gateway's execution environment gives it, and stays inside a few
//! megabytes of memory and disk: the smallest gateway it targets leaves
//! about 7 MB of disk and 14 MB of memory for the whole application.

mod addr;
mod agent;
mod bootstrap;
mod caps;
mod config;
mod firewall;
mod history;
mod http;
mod install;
mod pack;
mod probe;
#[cfg(feature = "receiver")]
mod receive;
mod report;
mod stats;
mod usp;
mod web;

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_CONFIG: &str = "/etc/reflex/config.json";

/// Per-process seed for probe phases, from the clock and the pid. Not for
/// anything security-sensitive.
pub fn rand_seed() -> u64 {
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let mut x = t ^ ((std::process::id() as u64) << 32);
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^ (x >> 33)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn main() {
    let mut args = std::env::args().skip(1);
    if std::env::args().nth(1).as_deref() == Some("pack") {
        std::process::exit(pack::cli(std::env::args().skip(2).collect()));
    }
    #[cfg(feature = "receiver")]
    if std::env::args().nth(1).as_deref() == Some("receive") {
        let args = std::env::args().skip(2).collect();
        std::process::exit(receive::cli(args, load_packs));
    }
    let mut path = std::env::var("REFLEX_CONFIG").unwrap_or_else(|_| DEFAULT_CONFIG.into());
    let mut once = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" | "-c" => path = args.next().unwrap_or_default(),
            "--once" => once = true,
            "--caps" => {
                println!("{}", serde_json::to_string(&caps::discover(None)).unwrap());
                return;
            }
            "--version" => {
                println!("reflex {VERSION}");
                return;
            }
            _ => {
                eprintln!("usage: reflex [--config PATH] [--once] [--caps] [--version]\n       reflex pack try TEMPLATE < OUTPUT");
                std::process::exit(2);
            }
        }
    }
    let cfg = match configuration(&path, !once) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("reflex: {e}");
            std::process::exit(1);
        }
    };

    // A CA that does not parse stops the agent: going on would mean either
    // reporting to a collector it cannot verify or trusting the public
    // roots the setting exists to exclude.
    if !cfg.bootstrap.collector_ca.is_empty() {
        if let Err(e) = web::set_collector_ca(&cfg.bootstrap.collector_ca) {
            eprintln!("reflex: {e}");
            std::process::exit(1);
        }
    }

    // --once reports after one round of every target, for checking a setup.
    let once_window = cfg
        .target
        .iter()
        .map(|t| Duration::from_secs(t.interval) + Duration::from_millis(t.timeout))
        .max()
        .unwrap_or_default();
    let agent = Arc::new(Mutex::new(agent::Agent::new(path, cfg)));
    eprintln!(
        "reflex {VERSION}: vantage {}",
        serde_json::to_string(&*agent.lock().unwrap().vantage).unwrap()
    );
    let socket = std::env::var("REFLEX_USP_SOCKET").ok();
    let service = (!once).then(|| usp::service::start(agent.clone(), socket));

    let mut pusher: Pushing = None;
    if !once {
        watch_for_stop();
        // Before the first window: an install is confirmed in seconds, and
        // the collector's settings decide what the first window measures.
        let cfg = agent.lock().unwrap().config.clone();
        let want = collector_wanted(&cfg);
        repoint(&mut pusher, &want);
        fetch_settings(&agent, &pusher);
        if let Some((_, p)) = pusher.as_mut() {
            let at = now();
            let mut live = {
                let mut a = agent.lock().unwrap();
                a.collector.status = p.status;
                a.live()
            };
            live.end = at;
            if let Err(e) = p.announce(at, &live.started_report().to_string()) {
                eprintln!("reflex: collector {}: {e}", p.status);
            }
            agent.lock().unwrap().collector.status = p.status;
        }
    }
    let pack = {
        let cfg = agent.lock().unwrap().config.clone();
        // --once reads everything once and reports; a running agent reads
        // each line once a window from its first window on.
        let window = if once { 0 } else { cfg.window_seconds };
        start_pack(&cfg.bootstrap.pack, window)
    };
    // The gateway's firewall, opened for where the agent talks to before
    // the first window has anything to send.
    let mut firewall = {
        let cfg = agent.lock().unwrap().config.clone();
        let mut hook = firewall::Hook::new(&cfg.bootstrap.firewall_command);
        if let Some(h) = hook.as_mut() {
            h.sync(firewall::destinations(&cfg, &collector_wanted(&cfg), &[]));
        }
        hook
    };
    loop {
        let window = if once {
            once_window
        } else {
            Duration::from_secs(agent.lock().unwrap().config.window_seconds)
        };
        let stopping = sleep_or_stop(window);
        let end = now();
        // Outside the lock: the chipset tool takes tens of milliseconds a
        // command and a Controller's Get must not wait for it.
        let collected = pack
            .as_ref()
            .map(|p| std::sync::Arc::new(p.lock().unwrap().close(end, window.as_secs())));
        let (closed, notices, history) = {
            let mut a = agent.lock().unwrap();
            let (c, n) = a.close_window(end, collected);
            (c, n, a.history.clone())
        };
        println!("{}", closed.bulk_data_report());
        if let Some(s) = &service {
            for n in notices {
                match n.trace_to.clone() {
                    Some((host, family)) if !host.is_empty() => {
                        // A trace takes seconds; the event waits for it,
                        // the window loop does not.
                        let s = s.clone();
                        std::thread::Builder::new()
                            .name("auto-trace".into())
                            .stack_size(128 * 1024)
                            .spawn(move || {
                                let mut n = n;
                                let path = addr::resolve(&host, 0, family)
                                    .map(|dst| {
                                        let t =
                                            probe::trace::trace(dst, 30, 3, Duration::from_secs(1));
                                        probe::trace::summary(&t)
                                    })
                                    .unwrap_or_default();
                                if let Some(a) = n.args.iter_mut().find(|(k, _)| k == "PathTrace") {
                                    a.1 = path;
                                }
                                s.event(&n);
                            })
                            .ok();
                    }
                    _ => s.event(&n),
                }
            }
        }

        // A Set may change the collector, and so may the bootstrap
        // command, whose URL the ACS can replace or rotate at any time.
        let want = collector_wanted(&closed.config);
        if let Some(h) = firewall.as_mut() {
            h.sync(firewall::destinations(
                &closed.config,
                &want,
                &firewall::used(&closed.targets),
            ));
        }
        repoint(&mut pusher, &want);
        let from_command = !closed.config.bootstrap.collector_url_command.is_empty();
        let mut state = match pusher.as_mut() {
            Some((_, p)) => {
                let (d, r) = p.deliver(&history, end, |w| w.bulk_data_report().to_string());
                if d.dropped > 0 {
                    eprintln!("reflex: {} windows left the history undelivered", d.dropped);
                }
                if let Err(e) = r {
                    eprintln!(
                        "reflex: collector {}, {} windows held: {e}",
                        p.status,
                        p.pending(&history)
                    );
                }
                report::CollectorState {
                    status: p.status,
                    last_delivery: p.last_delivery,
                    pending: p.pending(&history),
                    dropped: p.dropped,
                    bootstrapped: None,
                }
            }
            None => report::CollectorState {
                status: "Disabled",
                ..Default::default()
            },
        };
        if from_command && want.enable {
            state.bootstrapped = Some(web::without_userinfo(&want.url));
        }
        agent.lock().unwrap().collector = state;
        if once || stopping {
            // A clean stop has just delivered the window it cut short.
            return;
        }
        fetch_settings(&agent, &pusher);
    }
}

/// The configuration file, with what the installer gave in the environment
/// laid over it. A file that is not there is no error when the environment
/// says what to do.
fn configuration(path: &str, save: bool) -> Result<config::Config, String> {
    let Some(settings) = install::settings(|n| std::env::var(n).ok())? else {
        return config::Config::load(path);
    };
    let file = if std::path::Path::new(path).exists() {
        config::Config::load(path)?
    } else {
        config::Config::parse("{}")?
    };
    let Some(c) = install::applied(&file, &settings)? else {
        return Ok(file);
    };
    if save {
        if let Err(e) = c.save(path) {
            eprintln!("reflex: could not save {path}: {e}");
        }
    }
    Ok(c)
}

type Pushing = Option<(config::Collector, http::Pusher)>;

/// Where this configuration says to report: its own `Collector`, or
/// what the bootstrap command prints when one is configured.
fn collector_wanted(cfg: &config::Config) -> config::Collector {
    if cfg.bootstrap.collector_url_command.is_empty() {
        return cfg.collector.clone();
    }
    let url = bootstrap::collector_url(&cfg.bootstrap.collector_url_command);
    config::Collector {
        enable: url.is_some(),
        url: url.unwrap_or_default(),
        token: String::new(),
    }
}

fn repoint(pusher: &mut Pushing, want: &config::Collector) {
    if pusher.as_ref().map(|(c, _)| c) == Some(want) {
        return;
    }
    let old = pusher.take().map(|(_, p)| p);
    *pusher = want
        .enable
        .then(|| match web::parse_url(&want.url) {
            Ok(u) => Some((
                want.clone(),
                http::Pusher::replacing(old, u, want.token.clone()),
            )),
            Err(e) => {
                eprintln!("reflex: Collector.URL: {e}");
                None
            }
        })
        .flatten();
}

/// Asks the collector for this agent's settings and applies them when
/// they differ from what it runs. A gateway with no USP Controller has
/// no other way to be told what to measure.
fn fetch_settings(agent: &Arc<Mutex<agent::Agent>>, pusher: &Pushing) {
    let Some((_, p)) = pusher else { return };
    let Some(settings) = p.settings() else { return };
    let mut a = agent.lock().unwrap();
    match a.config.with_settings(&settings) {
        Ok(c) if c == *a.config => {}
        Ok(c) => {
            if let Err(e) = a.apply(c) {
                eprintln!("reflex: the collector's settings were not applied: {e}");
            }
        }
        Err(e) => eprintln!("reflex: the collector's settings were refused: {e}"),
    }
}

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn on_stop(_: libc::c_int) {
    STOP.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// A stop asked for politely ends the window early and reports it,
/// rather than losing what it measured.
fn watch_for_stop() {
    let handler = on_stop as extern "C" fn(libc::c_int) as libc::sighandler_t;
    unsafe {
        libc::signal(libc::SIGTERM, handler);
        libc::signal(libc::SIGINT, handler);
    }
}

/// Whether the agent's own program file has been removed. An
/// uninstall that deletes the package's files and tells nobody leaves
/// the process running from a file that is gone: a gateway's software
/// manager may remove a package from outside its container, where no
/// stop script or removal hook of the package is ever run.
fn uninstalled() -> bool {
    match std::fs::read_link("/proc/self/exe") {
        Ok(p) => p.to_string_lossy().ends_with(" (deleted)"),
        Err(_) => false,
    }
}

/// Sleeps for `window`, or until a stop is asked for or the agent finds
/// itself uninstalled; true when the agent should stop.
fn sleep_or_stop(window: Duration) -> bool {
    let until = std::time::Instant::now() + window;
    let mut ticks = 0u32;
    loop {
        if STOP.load(std::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        ticks += 1;
        if ticks.is_multiple_of(5) && uninstalled() {
            eprintln!("reflex: the program file is gone; reporting and stopping");
            return true;
        }
        let left = until.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(left.min(Duration::from_secs(1)));
    }
}

/// The packs `dirs` names, comma separated, merged into one, else those
/// compiled into the build.
fn load_packs(dirs: &str) -> Result<pack::runner::Pack, String> {
    let packs: Result<Vec<_>, String> = if dirs.trim().is_empty() {
        pack::embedded::packs().into_iter().collect()
    } else {
        dirs.split(',')
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(|d| {
                // A directory, or the name of a pack compiled in.
                if d.contains('/') {
                    pack::runner::Pack::load(d)
                } else {
                    pack::embedded::named(d)
                        .unwrap_or_else(|| Err(format!("this build carries no pack named {d}")))
                }
            })
            .collect()
    };
    packs.and_then(pack::runner::Pack::merge)
}

/// Collects with the packs the configuration file names. Their collection
/// runs on its own thread; the window loop takes their values when a
/// window closes.
fn start_pack(
    dirs: &str,
    window_s: u64,
) -> Option<std::sync::Arc<std::sync::Mutex<pack::runner::Runner>>> {
    match load_packs(dirs) {
        Ok(p) => {
            eprintln!(
                "reflex: pack {} with {} templates",
                p.recipe.name,
                p.templates.len()
            );
            let r = std::sync::Arc::new(std::sync::Mutex::new(
                pack::runner::Runner::new(p).reading_once_per(window_s),
            ));
            pack::runner::spawn(r.clone());
            Some(r)
        }
        Err(e) => {
            eprintln!("reflex: pack: {e}");
            None
        }
    }
}
