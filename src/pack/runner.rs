//! Runs a pack: each collection item on its own interval, its output
//! parsed by its template, and at the end of a window the latest records
//! (and the window's counts) rendered as named values.
//!
//! A reading replaces the item's previous one; a count adds to the
//! window's total and is cleared when the window closes. Collection runs
//! on its own thread, so a slow tool never delays a probe or the report.

use super::outputs::{render_read, Outputs, Slots};
use super::recipe::{Action, Item, Recipe};
use super::run::{resolve, run};
use super::template::{Parsed, Record, Template};
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A pack, read and compiled.
#[derive(Debug, Clone)]
pub struct Pack {
    pub recipe: Recipe,
    pub templates: Vec<(String, Template)>,
    pub outputs: Outputs,
}

impl Pack {
    /// Compiles a pack from its files' text: the recipe, each template as
    /// (name, text), and the outputs.
    pub fn compile(
        recipe: &str,
        templates: &[(&str, &str)],
        outputs: &str,
    ) -> Result<Pack, String> {
        let recipe = Recipe::parse(recipe)?;
        let mut ts = Vec::new();
        for (name, text) in templates {
            let t = Template::compile(text).map_err(|e| format!("templates/{name}.tpl {e}"))?;
            ts.push((name.to_string(), t));
        }
        Ok(Pack {
            recipe,
            templates: ts,
            outputs: Outputs::parse(outputs)?,
        })
    }

    /// Several packs as one, collected by one runner and reported as one
    /// `Pack`: the gateway's system figures beside a chipset's Wi-Fi.
    /// Template names must differ, since an item finds its template by
    /// name.
    pub fn merge(packs: Vec<Pack>) -> Result<Pack, String> {
        let mut it = packs.into_iter();
        let mut out = it.next().ok_or("no pack")?;
        for p in it {
            for (name, t) in p.templates {
                if out.template(&name).is_some() {
                    return Err(format!(
                        "packs {} and {} both have a template {name}",
                        out.recipe.name, p.recipe.name
                    ));
                }
                out.templates.push((name, t));
            }
            out.recipe.merge(p.recipe);
            out.outputs.merge(p.outputs);
        }
        Ok(out)
    }

    /// Reads a pack from a directory: `pack.recipe`, `templates/*.tpl`,
    /// `outputs`.
    pub fn load(dir: &str) -> Result<Pack, String> {
        let read = |p: &str| {
            std::fs::read_to_string(format!("{dir}/{p}")).map_err(|e| format!("{dir}/{p}: {e}"))
        };
        let mut tpls = Vec::new();
        let tdir = format!("{dir}/templates");
        let mut names: Vec<String> = std::fs::read_dir(&tdir)
            .map_err(|e| format!("{tdir}: {e}"))?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter_map(|n| n.strip_suffix(".tpl").map(str::to_string))
            .collect();
        names.sort();
        for n in names {
            tpls.push((n.clone(), read(&format!("templates/{n}.tpl"))?));
        }
        let refs: Vec<(&str, &str)> = tpls.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
        Pack::compile(&read("pack.recipe")?, &refs, &read("outputs")?)
    }

    fn template(&self, name: &str) -> Option<&Template> {
        self.templates
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| t)
    }
}

/// Where a followed file was read up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark {
    ino: u64,
    offset: u64,
}

#[derive(Clone, Debug)]
struct State {
    item: Item,
    due: u64,
    mark: Option<Mark>,
    latest: Parsed,
    /// Read since the last window closed: its values go in that window's
    /// report, and not again until it is read again.
    read: bool,
    /// Why the last collection failed: `NotFound`, `Exit`, `Timeout` or
    /// `Unreadable`.
    failed: Option<&'static str>,
}

impl State {
    fn new(item: Item) -> State {
        State {
            item,
            due: 0,
            mark: None,
            latest: Parsed::default(),
            read: false,
            failed: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Window {
    /// (count block, key value) -> sum, with the record it came from.
    counts: Vec<(String, String, u64, Record)>,
    collect_ms: u64,
}

/// The pack's state: what each item last produced, and the window so far.
#[derive(Clone, Debug)]
pub struct Runner {
    pack: Arc<Pack>,
    states: Vec<State>,
    window: Window,
    slots: Slots,
    error: Option<String>,
    /// The report window, in seconds: no item is read more often than a
    /// report is sent, since only its latest reading would travel.
    floor: u64,
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Runner {
    pub fn new(pack: Pack) -> Runner {
        let mut r = Runner::empty(Arc::new(pack));
        r.discover();
        r
    }

    fn empty(pack: Arc<Pack>) -> Runner {
        Runner {
            pack,
            states: Vec::new(),
            window: Window::default(),
            slots: Slots::default(),
            error: None,
            floor: 0,
        }
    }

    /// Reads no item more often than every `window_s` seconds, from the
    /// first reading on; `close` keeps it in step with the window after.
    pub fn reading_once_per(mut self, window_s: u64) -> Runner {
        self.floor = window_s;
        self
    }

    /// Lists the items afresh (an interface may have come up), keeping the
    /// state of those that remain.
    fn discover(&mut self) {
        match self.pack.recipe.expand() {
            Ok(items) => {
                let mut old = std::mem::take(&mut self.states);
                for item in items {
                    match old.iter().position(|s| s.item == item) {
                        Some(i) => self.states.push(old.swap_remove(i)),
                        None => self.states.push(State::new(item)),
                    }
                }
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Collects every item that is due at `now`; returns the seconds until
    /// the next one is.
    pub fn tick(&mut self, now: u64) -> u64 {
        let limit = self.pack.recipe.limit;
        for i in 0..self.states.len() {
            if self.states[i].due > now {
                continue;
            }
            let started = Instant::now();
            let (text, failed, mark) = {
                let s = &self.states[i];
                collect(&s.item.action, s.mark, limit)
            };
            self.window.collect_ms += started.elapsed().as_millis() as u64;
            let s = &mut self.states[i];
            s.due = now + s.item.every_s.max(self.floor);
            s.mark = mark;
            s.failed = failed;
            self.absorb(i, &text);
        }
        self.states
            .iter()
            .map(|s| s.due.saturating_sub(now))
            .min()
            .unwrap_or(60)
            .max(1)
    }

    /// Takes what item `i` printed: its records replace its last ones, and
    /// its counts add to the window's.
    fn absorb(&mut self, i: usize, text: &str) {
        let s = &mut self.states[i];
        let Some(t) = self.pack.template(s.item.template()) else {
            return;
        };
        let mut parsed = t.parse(text);
        // Each record carries the values the item was made with
        // (RADIO=wl0), so an output can key on them.
        for (_, recs) in &mut parsed.0 {
            for r in recs.iter_mut() {
                for (k, v) in &s.item.vars {
                    r.entry(k.clone())
                        .or_insert_with(|| Value::String(v.clone()));
                }
            }
        }
        for (c, by) in &t.counts {
            if let Some(recs) = parsed.get(c) {
                for r in recs {
                    let n = r.get(c).and_then(Value::as_u64).unwrap_or(0);
                    let key = r.get(by).map(Value::to_string).unwrap_or_default();
                    match self
                        .window
                        .counts
                        .iter_mut()
                        .find(|w| w.0 == *c && w.1 == key)
                    {
                        Some(w) => w.2 += n,
                        None => self.window.counts.push((c.clone(), key, n, r.clone())),
                    }
                }
            }
        }
        parsed
            .0
            .retain(|(b, _)| !t.counts.iter().any(|(c, _)| c == b));
        s.latest = parsed;
        s.read = true;
    }

    /// A runner that collects nothing itself: it is handed what a gateway
    /// collected, and reports it as that gateway's own agent would.
    #[cfg(feature = "receiver")]
    pub fn receiving(pack: Arc<Pack>) -> Runner {
        Runner::empty(pack)
    }

    /// What the gateway got from item `id`. An item no pack here has is
    /// left out.
    #[cfg(feature = "receiver")]
    pub fn received(&mut self, id: &str, text: &str, exit: i32) {
        let i = match self.states.iter().position(|s| s.item.id == id) {
            Some(i) => i,
            None => {
                // A gateway has a few dozen; the IDs are its own word.
                let Some(item) = (self.states.len() < 512)
                    .then(|| self.pack.recipe.item(id))
                    .flatten()
                else {
                    return;
                };
                self.states.push(State::new(item));
                self.states.len() - 1
            }
        };
        let run = matches!(self.states[i].item.action, Action::Run { .. });
        self.states[i].failed = match exit {
            0 => None,
            _ if !run => Some("Unreadable"),
            127 => Some("NotFound"),
            124 => Some("Timeout"),
            _ => Some("Exit"),
        };
        self.absorb(i, text);
    }

    /// Forgets the items the gateway no longer has, such as those of an
    /// interface that went.
    #[cfg(feature = "receiver")]
    pub fn keep(&mut self, ids: &[String]) {
        self.states.retain(|s| ids.contains(&s.item.id));
    }

    /// Closes the window: the values of the items read in it as (path,
    /// value) pairs, the window's counts included and then cleared. An
    /// item read every five minutes is in every fifth one-minute window,
    /// not all of them.
    ///
    /// Whatever is due is read first, so a reading is as old as the
    /// commands took and no older; `window_s` is the window's length, and
    /// from here on nothing is read more often than that.
    pub fn close(&mut self, now: u64, window_s: u64) -> Vec<(String, Value)> {
        self.floor = window_s;
        self.tick(now);
        let params = self.report(now);
        self.discover();
        params
    }

    /// The window's values, from what was read in it, which ends it.
    pub fn report(&mut self, now: u64) -> Vec<(String, Value)> {
        let mut records: Vec<(String, Record, bool)> = Vec::new();
        for s in &mut self.states {
            for (b, recs) in &s.latest.0 {
                records.extend(recs.iter().map(|r| (b.clone(), r.clone(), s.read)));
            }
            s.read = false;
        }
        for (c, _, n, r) in self.window.counts.drain(..) {
            let mut r = r;
            r.insert(c.clone(), json!(n));
            records.push((c, r, true));
        }
        let mut params = render_read(&self.pack.outputs, &records, &mut self.slots, now);
        let failed: Vec<String> = self
            .states
            .iter()
            .filter(|s| !s.item.optional)
            .filter_map(|s| s.failed.map(|why| format!("{}:{why}", s.item.id)))
            .collect();
        let status = match (&self.error, failed.len()) {
            (Some(_), _) => "Error_Recipe",
            (None, 0) if !self.states.is_empty() => "Collecting",
            (None, 0) => "Error_NothingToCollect",
            _ => "Error_Partial",
        };
        params.push(("Pack.Name".into(), json!(self.pack.recipe.name)));
        params.push(("Pack.Status".into(), json!(status)));
        params.push(("Pack.Items".into(), json!(self.states.len())));
        params.push(("Pack.ItemsFailed".into(), json!(failed.len())));
        params.push(("Pack.FailedItems".into(), json!(failed.join(","))));
        params.push(("Pack.CollectMS".into(), json!(self.window.collect_ms)));
        self.window.collect_ms = 0;
        params
    }
}

/// Runs or reads one item. Returns its text, why it failed if it did, and
/// for a followed file where it was read up to.
fn collect(
    action: &Action,
    mark: Option<Mark>,
    limit: usize,
) -> (String, Option<&'static str>, Option<Mark>) {
    match action {
        Action::Run { argv, timeout_s } => {
            let Some(prog) = argv.first().and_then(|p| resolve(p)) else {
                return (String::new(), Some("NotFound"), None);
            };
            let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
            let timeout = Duration::from_secs(*timeout_s);
            let o = run(&prog, &args, timeout, limit);
            let failed = match o.exit {
                Some(0) => None,
                Some(_) => Some("Exit"),
                None if u128::from(o.ms) >= timeout.as_millis() => Some("Timeout"),
                None => Some("NotFound"),
            };
            (o.stdout, failed, None)
        }
        Action::Read { path } => match std::fs::File::open(path) {
            Ok(f) => {
                let mut s = String::new();
                let ok = f.take(limit as u64).read_to_string(&mut s).is_ok();
                // A device-tree string ends in a NUL, which is not part
                // of what it says.
                let end = s.trim_end_matches('\0').len();
                s.truncate(end);
                (s, (!ok).then_some("Unreadable"), None)
            }
            Err(_) => (String::new(), Some("Unreadable"), None),
        },
        Action::Follow { path } => follow(path, mark, limit),
    }
}

/// What `path` gained since `mark`. The first read only marks the end: a
/// log's history before the agent started is not news. A file that shrank
/// or was replaced (rotated) is read from its start. At most `limit` bytes,
/// the newest, and whole lines only.
fn follow(
    path: &str,
    mark: Option<Mark>,
    limit: usize,
) -> (String, Option<&'static str>, Option<Mark>) {
    use std::os::unix::fs::MetadataExt;
    let Ok(mut f) = std::fs::File::open(path) else {
        return (String::new(), Some("Unreadable"), mark);
    };
    let Ok(md) = f.metadata() else {
        return (String::new(), Some("Unreadable"), mark);
    };
    let (ino, len) = (md.ino(), md.len());
    let from = match mark {
        None => return (String::new(), None, Some(Mark { ino, offset: len })),
        Some(m) if m.ino == ino && m.offset <= len => m.offset,
        Some(_) => 0,
    };
    let start = from.max(len.saturating_sub(limit as u64));
    let mut buf = Vec::new();
    if f.seek(SeekFrom::Start(start)).is_err() || f.take(len - start).read_to_end(&mut buf).is_err()
    {
        return (String::new(), Some("Unreadable"), mark);
    }
    // Only whole lines: an unfinished last line is read next time.
    let end = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let mut text = String::from_utf8_lossy(&buf[..end]).into_owned();
    if start > from {
        // Cut to the limit: drop the partial first line.
        if let Some(i) = text.find('\n') {
            text.drain(..=i);
        }
    }
    (
        text,
        None,
        Some(Mark {
            ino,
            offset: start + end as u64,
        }),
    )
}

/// Starts the pack's collection thread.
pub fn spawn(runner: Arc<Mutex<Runner>>) {
    std::thread::Builder::new()
        .name("pack".into())
        .stack_size(256 * 1024)
        .spawn(move || loop {
            let wait = runner.lock().map(|mut r| r.tick(now_s())).unwrap_or(5);
            std::thread::sleep(Duration::from_secs(wait));
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("reflex-runner-{}-{name}", std::process::id()))
    }

    #[test]
    fn follow_reads_only_what_the_file_gained_and_copes_with_rotation() {
        let p = tmp("log");
        std::fs::write(&p, "old 1\nold 2\n").unwrap();
        let path = p.to_str().unwrap();
        let (t, failed, m) = follow(path, None, 1024);
        assert!(
            failed.is_none() && t.is_empty(),
            "the first read only marks the end"
        );
        std::fs::OpenOptions::new()
            .append(true)
            .open(&p)
            .unwrap()
            .write_all(b"new 1\nnew 2\npart")
            .unwrap();
        let (t, _, m) = follow(path, m, 1024);
        assert_eq!(t, "new 1\nnew 2\n", "an unfinished line waits");
        std::fs::OpenOptions::new()
            .append(true)
            .open(&p)
            .unwrap()
            .write_all(b"ial\n")
            .unwrap();
        let (t, _, m) = follow(path, m, 1024);
        assert_eq!(t, "partial\n");
        // Rotated: replaced by a new, shorter file.
        std::fs::remove_file(&p).unwrap();
        std::fs::write(&p, "fresh\n").unwrap();
        let (t, _, _) = follow(path, m, 1024);
        assert_eq!(t, "fresh\n");
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn follow_keeps_the_newest_lines_when_too_much_arrived() {
        let p = tmp("big");
        std::fs::write(&p, "").unwrap();
        let path = p.to_str().unwrap();
        let (_, _, m) = follow(path, None, 16);
        std::fs::write(&p, "aaaaaaaa\nbbbbbbbb\ncccccccc\n").unwrap();
        let (t, _, _) = follow(path, m, 16);
        assert_eq!(t, "cccccccc\n");
        std::fs::remove_file(&p).ok();
    }

    use std::io::Write;

    #[test]
    fn a_window_reports_the_latest_readings_and_the_window_s_counts() {
        let log = tmp("pack-log");
        std::fs::write(&log, "").unwrap();
        let recipe = format!(
            "cpecontainers-recipe 1\nname t\neach R list wl0\nrun chanim.${{R}} 15 5 printf %s chspec\\nx\nfollow syslog 15 {}\n",
            log.display()
        );
        // printf with a literal "\n" argument is awkward; use echo instead.
        let recipe = recipe.replace("printf %s chspec\\nx", "echo busy 7");
        let pack = Pack::compile(
            &recipe,
            &[
                ("chanim", "busy {{ busy | int }}"),
                ("syslog", "<log name=\"d\">\nSTA {{ mac | mac }} gone\n<count name=\"gone\" by=\"mac\"/>\n</log>"),
            ],
            "bulkdata WiFi.Radio.{R}.Busy record.busy\nbulkdata WiFi.Station.{mac}.Gone gone.gone\n",
        )
        .unwrap();
        let mut r = Runner::new(pack);
        r.tick(0);
        std::fs::write(
            &log,
            "STA 02:00:00:00:00:01 gone\nSTA 02:00:00:00:00:01 gone\n",
        )
        .unwrap();
        r.tick(15);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&log)
            .unwrap()
            .write_all(b"STA 02:00:00:00:00:01 gone\n")
            .unwrap();
        r.tick(30);
        let p = r.close(60, 0);
        let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(get("WiFi.Radio.1.Busy"), Some(json!(7)));
        assert_eq!(
            get("WiFi.Station.1.Gone"),
            Some(json!(3)),
            "counts add up across the window"
        );
        assert_eq!(get("Pack.Status"), Some(json!("Collecting")));
        let p = r.close(120, 0);
        let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(
            get("WiFi.Station.1.Gone"),
            None,
            "and start again with the next window"
        );
        assert_eq!(get("WiFi.StationNumberOfEntries"), Some(json!(0)));
        std::fs::remove_file(&log).ok();
    }

    #[test]
    fn a_line_is_read_once_a_window_and_sent_in_the_window_it_was_read_in() {
        let pack = Pack::compile(
            "cpecontainers-recipe 1\nname t\neach R list wl0\nrun chanim.${R} 15 5 echo busy 7\nrun chains.${R} 300 5 echo chains 4\n",
            &[
                ("chanim", "busy {{ busy | int }}"),
                ("chains", "chains {{ chains | int }}"),
            ],
            "bulkdata WiFi.Radio.{R}.Busy record.busy\nbulkdata WiFi.Radio.{R}.Chains record.chains\n",
        )
        .unwrap();
        let mut r = Runner::new(pack).reading_once_per(60);
        let has = |p: &[(String, Value)], k: &str| p.iter().any(|(x, _)| x == k);
        let fast_due = |r: &Runner| {
            r.states
                .iter()
                .find(|s| s.item.id.starts_with("chanim"))
                .unwrap()
                .due
        };

        // The pack's own thread reads at start; the first window carries
        // everything.
        r.tick(0);
        r.tick(15);
        assert_eq!(
            fast_due(&r),
            60,
            "from the first window on, not read mid-window"
        );
        let first = r.close(60, 60);
        assert!(has(&first, "WiFi.Radio.1.Busy") && has(&first, "WiFi.Radio.1.Chains"));
        assert_eq!(
            fast_due(&r),
            120,
            "a 15 s line is next read when the next window closes"
        );

        // Ticks inside the window read nothing: only the last reading of
        // a window would be sent.
        for close in [120, 180, 240] {
            for t in [close - 45, close - 30, close - 15] {
                r.tick(t);
                assert_eq!(fast_due(&r), close, "not read mid-window");
            }
            let p = r.close(close, 60);
            assert!(has(&p, "WiFi.Radio.1.Busy"), "read as the window closes");
            assert!(
                !has(&p, "WiFi.Radio.1.Chains"),
                "a 300 s line is skipped in the windows between"
            );
            assert_eq!(
                p.iter()
                    .find(|(x, _)| x == "WiFi.RadioNumberOfEntries")
                    .map(|(_, v)| v.clone()),
                Some(json!(1)),
                "and its radio is still there"
            );
        }
        let fifth = r.close(300, 60);
        assert!(
            has(&fifth, "WiFi.Radio.1.Chains"),
            "and read again at its own interval"
        );
    }

    #[test]
    fn an_optional_item_that_fails_is_not_a_failed_item() {
        let pack = Pack::compile(
            "cpecontainers-recipe 1\nname t\nread up 60 /proc/uptime\noptional read speed 60 /nonexistent/speed\n",
            &[("up", "{{ up | number }} {{ _ }}"), ("speed", "{{ speed | int }}")],
            "bulkdata Up record.up\nbulkdata Speed record.speed\n",
        )
        .unwrap();
        let mut r = Runner::new(pack);
        let p = r.close(60, 0);
        let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(get("Pack.Status"), Some(json!("Collecting")));
        assert_eq!(get("Pack.ItemsFailed"), Some(json!(0)));
        assert_eq!(get("Pack.FailedItems"), Some(json!("")));
        assert!(get("Speed").is_none());
    }

    #[test]
    fn failed_items_are_named_with_why() {
        let pack = Pack::compile(
            "cpecontainers-recipe 1\nname t\nrun gone 15 5 no-such-program-here\nrun bad 15 5 false\nread missing 15 /nonexistent/reflex\nrun fine 15 5 true\n",
            &[("gone", "x"), ("bad", "x"), ("missing", "x"), ("fine", "x")],
            "",
        )
        .unwrap();
        let mut r = Runner::new(pack);
        r.tick(0);
        let p = r.close(60, 0);
        let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(get("Pack.Status"), Some(json!("Error_Partial")));
        assert_eq!(get("Pack.ItemsFailed"), Some(json!(3)));
        assert_eq!(
            get("Pack.FailedItems"),
            Some(json!("gone:NotFound,bad:Exit,missing:Unreadable"))
        );
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    fn pack(name: &str, item: &str) -> Pack {
        Pack::compile(
            &format!("cpecontainers-recipe 1\nname {name}\nread {item} 60 /proc/loadavg\n"),
            &[(item, "{{ load_1 | number }} {{ _ | rest }}")],
            &format!("bulkdata {name}.Load record.load_1"),
        )
        .unwrap()
    }

    #[test]
    fn packs_merge_into_one_and_template_names_must_differ() {
        let m = Pack::merge(vec![pack("a", "one"), pack("b", "two")]).unwrap();
        assert_eq!(m.recipe.name, "a+b");
        assert_eq!(m.templates.len(), 2);
        let e = Pack::merge(vec![pack("a", "one"), pack("b", "one")]).unwrap_err();
        assert!(e.contains("both have a template one"), "{e}");
    }

    #[test]
    fn every_build_carries_the_linux_pack() {
        let packs: Vec<Pack> = crate::pack::embedded::packs()
            .into_iter()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(packs[0].recipe.name, "linux");
        Pack::merge(packs).unwrap();
    }
}
