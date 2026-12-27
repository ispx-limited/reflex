//! A pack's `outputs` file: how its records become named values.
//!
//! ```text
//! bulkdata WiFi.Station.{mac}.SignalStrength station.signal_dbm
//! bulkdata WiFi.Radio.{RADIO}.Busy chanim.busy
//! bulkdata Pack.Model record.model
//! json all
//! ```
//!
//! `bulkdata PATH FIELD`: PATH is relative to reflex's root and may hold
//! one `{field}`, the record's key; FIELD is `block.field`. Each distinct
//! key under an object prefix (`WiFi.Station.`) gets an instance number,
//! kept while the key is seen and for `HOLD` seconds after, so a series in
//! a collector's history is one key's. When an object is full, the key
//! seen longest ago gives up its number.
//!
//! `bulkdata WiFi.Station.{mac}.Active present` reports whether each held
//! instance was seen this window. An instance that went is then still
//! reported, with `Active` false and its key (the paths whose field is
//! the key, `MACAddress`), until its number is given up, so a collector
//! keeps a client that left, with its history, and knows it left. Records of every collection item
//! that share the prefix share the numbering: a MAC's airtime and its
//! signal land on the same `WiFi.Station.N`. `<Object>NumberOfEntries` is
//! added for each numbered object, as TR-181 does, and is 0 when the
//! object has no instances this window.
//!
//! A record that one field does not identify is keyed on several, joined:
//! `WiFi.Scan.{RADIO/channel}.Name` is numbered by `wl0/36`, and
//! `scan.RADIO/channel` is that name as a value. `scan.obss+nocat` is the
//! sum of two whole-number fields.
//!
//! `bulkdata PATH count BLOCK with block.field` reports how many BLOCK
//! records share each instance's key, 0 where none do. An empty answer and
//! a command that failed both leave no records, so it is reported only
//! beside a record holding `block.field`, which the same command's output
//! ends with, for the same variables (the same RADIO).
//!
//! `bulkdata PATH percent block.a of block.b` reports a as a percentage of
//! b, both of one record: a scan's busy milliseconds of the milliseconds it
//! listened. `bulkdata PATH share block.a of block.b` does the same for
//! counters that only grow, taking how far each moved since the instance
//! was last read: a radio's busy time of its time on the channel. It is
//! left out of the first reading, and of one where b did not move or
//! either went back (the gateway restarted). Fields joined with `+` and
//! `-` are added and taken away first: `busy_ms-tx_ms`.
//!
//! `json` lines are for consumers that take records whole; reflex's
//! exporter does not use them yet.

use super::template::Record;
use serde_json::Value;

/// Seconds a key's instance number is held after it was last seen: a
/// client that left today is still listed, as gone.
pub const HOLD: u64 = 86_400;
/// Instances per object at most; more keys are counted, not reported.
pub const MAX_INSTANCES: usize = 64;

/// The FIELD of a line that reports presence rather than a record's value.
const PRESENT: &str = "present";

/// `FIELD` of a record: one field, several joined with `/`, or several
/// added and taken away, joined with `+` and `-`. None unless every one
/// is there.
fn lookup(r: &Record, spec: &str) -> Option<Value> {
    if spec.contains('/') {
        let parts: Option<Vec<String>> = spec.split('/').map(|f| r.get(f).map(text)).collect();
        return Some(Value::String(parts?.join("/")));
    }
    if spec.contains(['+', '-']) {
        return number(r, spec).map(whole);
    }
    r.get(spec).cloned()
}

/// The number `spec` comes to in a record: one field, or several joined
/// with `+` and `-`.
fn number(r: &Record, spec: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut sign = 1.0;
    let mut rest = spec;
    loop {
        let end = rest.find(['+', '-']).unwrap_or(rest.len());
        total += sign * r.get(&rest[..end]).and_then(Value::as_f64)?;
        if end == rest.len() {
            return Some(total);
        }
        sign = if rest.as_bytes()[end] == b'-' {
            -1.0
        } else {
            1.0
        };
        rest = &rest[end + 1..];
    }
}

/// A number as a collector should read it: whole when it is, to one
/// decimal place when it is not.
fn whole(v: f64) -> Value {
    let v = (v * 10.0).round() / 10.0;
    if v.fract() == 0.0 && v.abs() < 9e15 {
        Value::from(v as i64)
    } else {
        Value::from(v)
    }
}

/// What a line reports of its field, when not the field itself.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Of {
    /// The field as a percentage of this one, of the same record.
    Percent(String),
    /// How far the field moved since the instance was last read, as a
    /// percentage of how far this one did.
    Share(String),
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// A count of one block's records by an object's key.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Count {
    prefix: String,
    key: String,
    suffix: String,
    block: String,
    /// The record that says the counted block was read, (block, field).
    with: (String, String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Map {
    /// `WiFi.Station.` (empty for a path with no key).
    prefix: String,
    /// The record field naming the instance, `mac`.
    key: Option<String>,
    /// After the instance: `.SignalStrength`, or the whole path.
    suffix: String,
    block: String,
    field: String,
    of: Option<Of>,
}

/// A parsed `outputs` file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outputs {
    maps: Vec<Map>,
    counts: Vec<Count>,
}

impl Outputs {
    /// Adds another pack's outputs to these.
    pub fn merge(&mut self, other: Outputs) {
        self.maps.extend(other.maps);
        self.counts.extend(other.counts);
    }

    pub fn parse(text: &str) -> Result<Outputs, String> {
        let mut maps = Vec::new();
        let mut counts = Vec::new();
        for (i, l) in text.lines().enumerate() {
            let n = i + 1;
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let w: Vec<&str> = l.split_whitespace().collect();
            match w.as_slice() {
                ["json", "all"] => {}
                ["bulkdata", path, "count", block, "with", with] => {
                    let (Some((prefix, rest)), Some((b, f))) =
                        (path.split_once('{'), with.split_once('.'))
                    else {
                        return Err(format!("outputs line {n}: a count needs a {{key}} in its path and with block.field"));
                    };
                    let Some((key, suffix)) = rest.split_once('}') else {
                        return Err(format!("outputs line {n}: a {{ without its }} in {path:?}"));
                    };
                    counts.push(Count {
                        prefix: prefix.to_string(),
                        key: key.to_string(),
                        suffix: suffix.to_string(),
                        block: block.to_string(),
                        with: (b.to_string(), f.to_string()),
                    });
                }
                ["bulkdata", path, how @ ("percent" | "share"), field, "of", of] => {
                    let (Some((block, field)), Some((of_block, of))) =
                        (field.split_once('.'), of.split_once('.'))
                    else {
                        return Err(format!("outputs line {n}: {how} needs block.field of block.field"));
                    };
                    if block != of_block {
                        return Err(format!("outputs line {n}: {how} takes both fields from one block, got {block:?} and {of_block:?}"));
                    }
                    let (prefix, key, suffix) = split_path(path, n)?;
                    maps.push(Map {
                        prefix,
                        key,
                        suffix,
                        block: block.to_string(),
                        field: field.to_string(),
                        of: Some(if *how == "share" {
                            Of::Share(of.to_string())
                        } else {
                            Of::Percent(of.to_string())
                        }),
                    });
                }
                ["bulkdata", path, field] => {
                    let (block, field) = if *field == PRESENT {
                        ("", PRESENT)
                    } else if let Some(bf) = field.split_once('.') {
                        bf
                    } else {
                        return Err(format!("outputs line {n}: the field is block.field, got {field:?}"));
                    };
                    if field == PRESENT && !path.contains('{') {
                        return Err(format!("outputs line {n}: present needs a {{key}} in its path"));
                    }
                    let (prefix, key, suffix) = split_path(path, n)?;
                    maps.push(Map {
                        prefix,
                        key,
                        suffix,
                        block: block.to_string(),
                        field: field.to_string(),
                        of: None,
                    });
                }
                _ => {
                    return Err(format!(
                        "outputs line {n}: expected `bulkdata PATH block.field` or `json all`, got {l:?}"
                    ))
                }
            }
        }
        Ok(Outputs { maps, counts })
    }
}

/// A path's prefix, the field that names its instance, and what follows.
fn split_path(path: &str, n: usize) -> Result<(String, Option<String>, String), String> {
    let (prefix, key, suffix) = match (path.find('{'), path.find('}')) {
        (Some(a), Some(b)) if a < b => {
            if path[b + 1..].contains('{') {
                return Err(format!("outputs line {n}: one {{key}} per path"));
            }
            (
                path[..a].to_string(),
                Some(path[a + 1..b].to_string()),
                path[b + 1..].to_string(),
            )
        }
        (None, None) => (String::new(), None, path.to_string()),
        _ => return Err(format!("outputs line {n}: a {{ without its }} in {path:?}")),
    };
    if key.is_some() && !prefix.ends_with('.') {
        return Err(format!(
            "outputs line {n}: {{key}} must be a whole path segment"
        ));
    }
    Ok((prefix, key, suffix))
}

/// Instance numbers by key, per object prefix, held across windows.
#[derive(Clone, Debug, Default)]
pub struct Slots {
    // (prefix, key, number, last seen)
    held: Vec<(String, String, usize, u64)>,
    // What a `share` line last read at a path: (path, field, of, when).
    last: Vec<(String, f64, f64, u64)>,
}

impl Slots {
    /// The instance number of `key` under `prefix`. When the object is
    /// full, the key seen longest ago, if not seen at `now`, gives up its
    /// number; none when every instance was seen at `now`.
    fn number(&mut self, prefix: &str, key: &str, now: u64) -> Option<usize> {
        if let Some(h) = self.held.iter_mut().find(|h| h.0 == prefix && h.1 == key) {
            h.3 = now;
            return Some(h.2);
        }
        let used: Vec<usize> = self
            .held
            .iter()
            .filter(|h| h.0 == prefix)
            .map(|h| h.2)
            .collect();
        if used.len() >= MAX_INSTANCES {
            let oldest = self
                .held
                .iter_mut()
                .filter(|h| h.0 == prefix && h.3 < now)
                .min_by_key(|h| h.3)?;
            oldest.1 = key.to_string();
            oldest.3 = now;
            return Some(oldest.2);
        }
        let n = (1..).find(|n| !used.contains(n))?;
        self.held
            .push((prefix.to_string(), key.to_string(), n, now));
        Some(n)
    }

    fn expire(&mut self, now: u64) {
        self.held.retain(|h| now.saturating_sub(h.3) < HOLD);
        self.last.retain(|l| now.saturating_sub(l.3) < HOLD);
    }

    /// How far `a` moved since `path` was last read, as a percentage of
    /// how far `b` did, and keeps both for the next reading. None for a
    /// first reading, when `b` has not moved, or when either went back.
    fn share(&mut self, path: &str, a: f64, b: f64, now: u64) -> Option<f64> {
        let Some(l) = self.last.iter_mut().find(|l| l.0 == path) else {
            self.last.push((path.to_string(), a, b, now));
            return None;
        };
        let (da, db) = (a - l.1, b - l.2);
        (l.1, l.2, l.3) = (a, b, now);
        (da >= 0.0 && db > 0.0).then(|| 100.0 * da / db)
    }
}

/// Renders records as (path, value) pairs, every one of them read this
/// window. `records` lists every record of every collection item as
/// (block, record).
#[cfg(test)]
pub fn render(
    out: &Outputs,
    records: &[(String, Record)],
    slots: &mut Slots,
    now: u64,
) -> Vec<(String, Value)> {
    let all: Vec<(String, Record, bool)> = records
        .iter()
        .map(|(b, r)| (b.clone(), r.clone(), true))
        .collect();
    render_read(out, &all, slots, now)
}

/// `render`, for records each marked with whether its item was read
/// since the last window. Every record keeps its instance its number and
/// counts as there, so an object read every five minutes is not gone in
/// the four windows between; only a record read this window puts its
/// values in the report. A value travels when it was read, at its own
/// item's interval: a client's signal every window, a radio's antenna
/// chains every fifth.
pub fn render_read(
    out: &Outputs,
    records: &[(String, Record, bool)],
    slots: &mut Slots,
    now: u64,
) -> Vec<(String, Value)> {
    slots.expire(now);
    let mut params: Vec<(String, Value)> = Vec::new();
    // Every numbered object is counted, an empty one as 0, so a collector
    // learns its last instance went rather than keeping the old count.
    let mut seen: Vec<(String, Vec<usize>)> = Vec::new();
    for m in out.maps.iter().filter(|m| m.key.is_some()) {
        if !seen.iter().any(|(p, _)| *p == m.prefix) {
            seen.push((m.prefix.clone(), Vec::new()));
        }
    }
    for m in out.maps.iter().filter(|m| m.field != PRESENT) {
        for (_, r, read) in records.iter().filter(|(b, _, _)| *b == m.block) {
            // A line that reports a percentage needs both its fields, or
            // the record is another line's.
            let pair = match &m.of {
                None => None,
                Some(Of::Percent(of)) | Some(Of::Share(of)) => {
                    match (number(r, &m.field), number(r, of)) {
                        (Some(a), Some(b)) => Some((a, b)),
                        _ => continue,
                    }
                }
            };
            let v = match pair {
                Some(_) => Value::Null,
                None => match lookup(r, &m.field) {
                    // A list (a `join` placeholder) is one value to a
                    // collector.
                    Some(Value::Array(a)) => {
                        Value::String(a.iter().map(text).collect::<Vec<_>>().join(","))
                    }
                    Some(other) => other,
                    None => continue,
                },
            };
            let path = match &m.key {
                None => m.suffix.clone(),
                Some(k) => {
                    let Some(kv) = lookup(r, k).map(|v| text(&v)) else {
                        continue;
                    };
                    let Some(n) = slots.number(&m.prefix, &kv, now) else {
                        continue;
                    };
                    if let Some((_, ns)) = seen.iter_mut().find(|(p, _)| *p == m.prefix) {
                        if !ns.contains(&n) {
                            ns.push(n)
                        }
                    }
                    format!("{}{n}{}", m.prefix, m.suffix)
                }
            };
            if !*read || params.iter().any(|(p, _)| *p == path) {
                continue;
            }
            let v = match (&m.of, pair) {
                (Some(Of::Percent(_)), Some((a, b))) if b > 0.0 => 100.0 * a / b,
                (Some(Of::Share(_)), Some((a, b))) => match slots.share(&path, a, b, now) {
                    Some(p) => p,
                    None => continue,
                },
                (None, _) => {
                    params.push((path, v));
                    continue;
                }
                _ => continue,
            };
            let v = whole(v.clamp(0.0, 100.0));
            params.push((path, v));
        }
    }
    for c in &out.counts {
        let read = |k: &Record| {
            records.iter().any(|(b, r, read)| {
                *read
                    && *b == c.with.0
                    && r.contains_key(&c.with.1)
                    && c.key
                        .split('/')
                        .all(|f| r.get(f).is_none_or(|v| Some(v) == k.get(f)))
            })
        };
        for m in out.maps.iter().filter(|m| m.prefix == c.prefix) {
            for (_, r, _) in records.iter().filter(|(b, _, _)| *b == m.block) {
                let Some(key) = lookup(r, &c.key) else {
                    continue;
                };
                let Some(n) = slots.number(&c.prefix, &text(&key), now) else {
                    continue;
                };
                let path = format!("{}{n}{}", c.prefix, c.suffix);
                if params.iter().any(|(p, _)| *p == path) || !read(r) {
                    continue;
                }
                let of = records
                    .iter()
                    .filter(|(b, x, _)| *b == c.block && lookup(x, &c.key).as_ref() == Some(&key))
                    .count();
                params.push((path, Value::from(of)));
            }
        }
    }
    // Presence: every held instance, the ones not seen this window with
    // their key, so a collector can say which client it was.
    for p in out.maps.iter().filter(|m| m.field == PRESENT) {
        let here = seen
            .iter()
            .find(|(x, _)| *x == p.prefix)
            .map(|(_, ns)| ns.clone())
            .unwrap_or_default();
        let mut held: Vec<&(String, String, usize, u64)> =
            slots.held.iter().filter(|h| h.0 == p.prefix).collect();
        held.sort_by_key(|h| h.2);
        for (_, key, n, _) in held {
            let present = here.contains(n);
            params.push((format!("{}{n}{}", p.prefix, p.suffix), Value::Bool(present)));
            if present {
                continue;
            }
            for k in out
                .maps
                .iter()
                .filter(|m| m.prefix == p.prefix && m.key.as_deref() == Some(m.field.as_str()))
            {
                let path = format!("{}{n}{}", k.prefix, k.suffix);
                if !params.iter().any(|(x, _)| *x == path) {
                    params.push((path, Value::String(key.clone())));
                }
            }
        }
    }
    for (prefix, ns) in seen {
        // WiFi.Station. -> WiFi.StationNumberOfEntries: the instances seen
        // this window, not those reported as gone.
        params.push((
            format!("{}NumberOfEntries", prefix.trim_end_matches('.')),
            Value::from(ns.len()),
        ));
    }
    params
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rec(v: Value) -> Record {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn a_share_is_how_far_a_counter_moved_between_two_readings() {
        let o = Outputs::parse(
            "bulkdata WiFi.Radio.{RADIO}.Busy share air.busy_ms-tx_ms of air.active_ms\nbulkdata WiFi.Radio.{RADIO}.Tx share air.tx_ms of air.active_ms\n",
        )
        .unwrap();
        let read = |active: u64, busy: u64, tx: u64| {
            vec![(
                "air".to_string(),
                rec(
                    json!({"RADIO": "phy0-ap0", "active_ms": active, "busy_ms": busy, "tx_ms": tx}),
                ),
            )]
        };
        let mut slots = Slots::default();
        let get =
            |p: &[(String, Value)], k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());

        let p = render(&o, &read(100_000, 40_000, 10_000), &mut slots, 0);
        assert_eq!(
            get(&p, "WiFi.Radio.1.Busy"),
            None,
            "one reading is no share"
        );
        assert_eq!(get(&p, "WiFi.RadioNumberOfEntries"), Some(json!(1)));

        // A minute on: busy for 24 s of it, 6 s of that sending.
        let p = render(&o, &read(160_000, 64_000, 16_000), &mut slots, 60);
        assert_eq!(get(&p, "WiFi.Radio.1.Busy"), Some(json!(30)));
        assert_eq!(get(&p, "WiFi.Radio.1.Tx"), Some(json!(10)));

        // The gateway restarted: its counters start again from nothing.
        let p = render(&o, &read(5_000, 1_000, 500), &mut slots, 120);
        assert_eq!(
            get(&p, "WiFi.Radio.1.Busy"),
            None,
            "a counter that went back"
        );
        let p = render(&o, &read(65_000, 13_000, 3_500), &mut slots, 180);
        assert_eq!(
            get(&p, "WiFi.Radio.1.Tx"),
            Some(json!(5)),
            "and is measured from there"
        );

        // Nothing moved: the driver has not counted since.
        let p = render(&o, &read(65_000, 13_000, 3_500), &mut slots, 240);
        assert_eq!(get(&p, "WiFi.Radio.1.Tx"), None);
    }

    #[test]
    fn a_percent_is_one_field_of_another_in_the_same_record() {
        let o = Outputs::parse(
            "bulkdata WiFi.Scan.{RADIO/channel}.Channel survey.channel\nbulkdata WiFi.Scan.{RADIO/channel}.Busy percent survey.busy_ms of survey.active_ms\n",
        )
        .unwrap();
        let records = vec![
            (
                "survey".to_string(),
                rec(json!({"RADIO": "phy0-ap0", "channel": 1, "active_ms": 112, "busy_ms": 14})),
            ),
            // A channel the scan did not visit, and one whose time is
            // not a number: neither has a share.
            (
                "survey".to_string(),
                rec(json!({"RADIO": "phy0-ap0", "channel": 2})),
            ),
            (
                "survey".to_string(),
                rec(
                    json!({"RADIO": "phy0-ap0", "channel": 3, "active_ms": "in use", "busy_ms": 900}),
                ),
            ),
        ];
        let mut slots = Slots::default();
        let p = render(&o, &records, &mut slots, 0);
        let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(get("WiFi.Scan.1.Busy"), Some(json!(12.5)));
        assert_eq!(get("WiFi.Scan.2.Channel"), Some(json!(2)));
        assert_eq!(get("WiFi.Scan.2.Busy"), None);
        assert_eq!(get("WiFi.Scan.3.Busy"), None);
        assert_eq!(get("WiFi.ScanNumberOfEntries"), Some(json!(3)));
    }

    #[test]
    fn a_share_wants_both_fields_from_one_block() {
        let e = Outputs::parse(
            "bulkdata WiFi.Radio.{RADIO}.Busy share air.busy_ms of survey.active_ms\n",
        )
        .unwrap_err();
        assert!(e.contains("one block"), "{e}");
    }

    #[test]
    fn records_become_numbered_paths_shared_across_items() {
        let o = Outputs::parse(
            "bulkdata WiFi.Station.{mac}.SignalStrength station.signal\nbulkdata WiFi.Station.{mac}.AirtimeUse airtime.air\njson all\n",
        )
        .unwrap();
        let records = vec![
            (
                "station".to_string(),
                rec(json!({"mac": "02:00:00:00:00:01", "signal": -60})),
            ),
            (
                "station".to_string(),
                rec(json!({"mac": "02:00:00:00:00:02", "signal": -70})),
            ),
            (
                "airtime".to_string(),
                rec(json!({"mac": "02:00:00:00:00:02", "air": 3.1})),
            ),
        ];
        let mut slots = Slots::default();
        let p = render(&o, &records, &mut slots, 0);
        let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(get("WiFi.Station.1.SignalStrength"), Some(json!(-60)));
        assert_eq!(get("WiFi.Station.2.SignalStrength"), Some(json!(-70)));
        assert_eq!(
            get("WiFi.Station.2.AirtimeUse"),
            Some(json!(3.1)),
            "the MAC's airtime is on its own instance"
        );
        assert_eq!(get("WiFi.StationNumberOfEntries"), Some(json!(2)));
    }

    #[test]
    fn a_key_keeps_its_number_and_a_freed_number_is_held() {
        let o = Outputs::parse("bulkdata WiFi.Station.{mac}.X s.x").unwrap();
        let r = |m: &str| ("s".to_string(), rec(json!({"mac": m, "x": 1})));
        let mut slots = Slots::default();
        render(&o, &[r("a"), r("b")], &mut slots, 0);
        let p = render(&o, &[r("b"), r("c")], &mut slots, 60);
        let paths: Vec<&str> = p.iter().map(|(x, _)| x.as_str()).collect();
        assert!(
            paths.contains(&"WiFi.Station.2.X") && paths.contains(&"WiFi.Station.3.X"),
            "{paths:?}"
        );
        let p = render(&o, &[r("d")], &mut slots, 60 + HOLD + 1);
        assert_eq!(p[0].0, "WiFi.Station.1.X");
    }

    #[test]
    fn a_list_reaches_a_collector_comma_separated() {
        let o = Outputs::parse("bulkdata WiFi.Station.{mac}.OUIs s.ouis").unwrap();
        let r = (
            "s".to_string(),
            rec(json!({"mac": "a", "ouis": ["00:50:F2", "00:0C:E7"]})),
        );
        let p = render(&o, &[r], &mut Slots::default(), 0);
        assert_eq!(
            p[0],
            (
                "WiFi.Station.1.OUIs".to_string(),
                json!("00:50:F2,00:0C:E7")
            )
        );
    }

    #[test]
    fn broadcom_wl_says_which_network_a_client_is_on_and_what_the_network_is_for() {
        let o = Outputs::parse(include_str!("../../packs/broadcom-wl/outputs")).unwrap();
        let records = vec![
            (
                "record".to_string(),
                rec(json!({"BSS": "wl0", "map": "0x1", "role": "Fronthaul-BSS"})),
            ),
            (
                "record".to_string(),
                rec(json!({"BSS": "wl0.2", "map": "0x2", "role": "Backhaul-BSS"})),
            ),
            (
                "record".to_string(),
                rec(json!({"BSS": "wl0.2", "ssid": "Home-1234_BH"})),
            ),
            (
                "record".to_string(),
                rec(json!({"RADIO": "wl0", "temp_c": 54})),
            ),
            (
                "station".to_string(),
                rec(json!({"BSS": "wl0.2", "mac": "02:00:00:00:00:09"})),
            ),
        ];
        let p = render(&o, &records, &mut Slots::default(), 0);
        let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(get("WiFi.BSS.2.Name"), Some(json!("wl0.2")));
        assert_eq!(get("WiFi.BSS.2.Role"), Some(json!("Backhaul-BSS")));
        assert_eq!(get("WiFi.BSS.2.SSID"), Some(json!("Home-1234_BH")));
        assert_eq!(
            get("WiFi.BSSNumberOfEntries"),
            Some(json!(2)),
            "a radio's records are not networks"
        );
        assert_eq!(get("WiFi.Station.1.Interface"), Some(json!("wl0.2")));
    }

    #[test]
    fn an_object_with_no_instances_counts_zero() {
        let o = Outputs::parse("bulkdata WiFi.Station.{mac}.X s.x\nbulkdata Pack.Y r.y").unwrap();
        let p = render(&o, &[], &mut Slots::default(), 0);
        assert_eq!(
            p,
            vec![("WiFi.StationNumberOfEntries".to_string(), json!(0))]
        );
    }

    #[test]
    fn a_key_that_went_is_reported_gone_with_its_key_until_its_number_is_given_up() {
        let o = Outputs::parse(
            "bulkdata WiFi.Station.{mac}.MACAddress s.mac\nbulkdata WiFi.Station.{mac}.X s.x\nbulkdata WiFi.Station.{mac}.Active present",
        )
        .unwrap();
        let r = |m: &str| ("s".to_string(), rec(json!({"mac": m, "x": 1})));
        let mut slots = Slots::default();
        render(&o, &[r("a"), r("b")], &mut slots, 0);
        let p = render(&o, &[r("b")], &mut slots, 60);
        let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(get("WiFi.Station.1.Active"), Some(json!(false)));
        assert_eq!(
            get("WiFi.Station.1.MACAddress"),
            Some(json!("a")),
            "said which"
        );
        assert_eq!(
            get("WiFi.Station.1.X"),
            None,
            "no reading for one that went"
        );
        assert_eq!(get("WiFi.Station.2.Active"), Some(json!(true)));
        assert_eq!(get("WiFi.StationNumberOfEntries"), Some(json!(1)));
        let p = render(&o, &[r("b")], &mut slots, HOLD + 1);
        assert!(
            !p.iter().any(|(x, _)| x.starts_with("WiFi.Station.1.")),
            "{p:?}"
        );
    }

    #[test]
    fn a_full_object_gives_the_oldest_absent_key_s_number_to_a_new_one() {
        let o = Outputs::parse("bulkdata WiFi.Station.{mac}.X s.x").unwrap();
        let r = |m: String| ("s".to_string(), rec(json!({"mac": m, "x": 1})));
        let mut slots = Slots::default();
        render(&o, &[r("old".into())], &mut slots, 0);
        let many: Vec<_> = (1..MAX_INSTANCES).map(|i| r(format!("k{i}"))).collect();
        render(&o, &many, &mut slots, 10);
        let p = render(&o, &[r("new".into())], &mut slots, 20);
        assert_eq!(
            p[0].0, "WiFi.Station.1.X",
            "old's number, it was seen longest ago"
        );
    }

    #[test]
    fn a_bad_outputs_line_says_which() {
        for (t, says) in [
            ("bulkdata A.{m}.B nodot", "block.field"),
            ("bulkdata A.{m.B s.x", "without its"),
            ("bulkdata A{m}.B s.x", "whole path segment"),
            ("send A s.x", "expected"),
            ("bulkdata A.B present", "present needs"),
        ] {
            assert!(Outputs::parse(t).unwrap_err().contains(says), "{t}");
        }
    }

    const SURVEY: &str = "bulkdata WiFi.Scan.{RADIO/channel}.Name survey.RADIO/channel\n\
        bulkdata WiFi.Scan.{RADIO/channel}.Busy survey.obss+nocat\n\
        bulkdata WiFi.Scan.{RADIO/channel}.APCount count neighbour with record.heard\n";

    fn survey() -> Vec<(String, Record)> {
        let row = |radio: &str, ch: u64, obss: u64| {
            rec(json!({"RADIO": radio, "channel": ch, "obss": obss, "nocat": 3}))
        };
        vec![
            ("survey".into(), row("wl0", 36, 1)),
            ("survey".into(), row("wl1", 1, 16)),
            ("survey".into(), row("wl1", 6, 2)),
            (
                "neighbour".into(),
                rec(json!({"RADIO": "wl1", "channel": 1})),
            ),
            (
                "neighbour".into(),
                rec(json!({"RADIO": "wl1", "channel": 1})),
            ),
            ("record".into(), rec(json!({"RADIO": "wl1", "heard": 2}))),
        ]
    }

    fn value<'a>(p: &'a [(String, Value)], name: &str, field: &str) -> Option<&'a Value> {
        let named = p.iter().find(|(_, v)| *v == json!(name))?;
        let path = named.0.replace("Name", field);
        p.iter().find(|(k, _)| *k == path).map(|(_, v)| v)
    }

    #[test]
    fn records_are_counted_by_a_key_of_two_fields() {
        let out = Outputs::parse(SURVEY).unwrap();
        let p = render(&out, &survey(), &mut Slots::default(), 0);
        assert_eq!(value(&p, "wl1/1", "APCount"), Some(&json!(2)));
        assert_eq!(value(&p, "wl1/1", "Busy"), Some(&json!(19)));
        // Heard nobody there, which is a reading.
        assert_eq!(value(&p, "wl1/6", "APCount"), Some(&json!(0)));
        // wl0's neighbours were never read, which is not.
        assert_eq!(value(&p, "wl0/36", "Busy"), Some(&json!(4)));
        assert_eq!(value(&p, "wl0/36", "APCount"), None);
    }

    #[test]
    fn a_count_travels_only_in_the_window_it_was_read_in() {
        let out = Outputs::parse(SURVEY).unwrap();
        let old: Vec<(String, Record, bool)> =
            survey().into_iter().map(|(b, r)| (b, r, false)).collect();
        let p = render_read(&out, &old, &mut Slots::default(), 0);
        assert_eq!(p, [("WiFi.ScanNumberOfEntries".to_string(), json!(3))]);
    }

    #[test]
    fn a_sum_needs_every_field() {
        let r = rec(json!({"a": 1, "b": 2}));
        assert_eq!(lookup(&r, "a+b"), Some(json!(3)));
        assert_eq!(lookup(&r, "a+c"), None);
        assert_eq!(lookup(&r, "a/c"), None);
    }
}
