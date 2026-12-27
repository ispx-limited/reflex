//! Templates: text that looks like the output it parses, with each value
//! replaced by a named, typed placeholder (docs/packs.md, section 2).
//!
//! A template is compiled once and matched against a command's output or
//! a log's new lines, giving records: named lists of field maps. Matching
//! is line by line with a fixed set of typed placeholders and short
//! backtracking, not regular expressions: a few kilobytes of code,
//! predictable time on a gateway's CPU, and templates anyone can read.
//!
//! Blocks:
//!
//! - lines outside any block form one record, named `record`;
//! - `<group name=".." key="..">`: the first line starts a record, the
//!   others fill it in any order, first value wins;
//! - `<table name=".." key=".." header="..">`: rows after the line holding
//!   the header text, until the first line that is not a row;
//! - `<log name="..">`: every input line that matches a line of the block
//!   is a record; `<count name=".." by=".."/>` inside it counts them by a
//!   field.
//!
//! A template line with no placeholder is an anchor: the template line
//! after it only matches the input line straight after the anchor's. That
//! is how a pair such as `tx nrate` and the rate on the next line is kept
//! apart from `rx nrate` and its rate.

use serde_json::{Map, Number, Value};
use std::fmt;

/// One record: field name to value.
pub type Record = Map<String, Value>;

/// Records by block name, in the template's order.
///
/// Lists rather than maps throughout this module: a handful of entries
/// each, and every map type instantiated is code on a gateway that has
/// none to spare (docs/packs.md, section 5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed(pub Vec<(String, Vec<Record>)>);

impl Parsed {
    pub fn get(&self, block: &str) -> Option<&Vec<Record>> {
        self.0.iter().find(|(n, _)| n == block).map(|(_, r)| r)
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn insert(&mut self, block: String, recs: Vec<Record>) {
        self.0.push((block, recs));
    }

    /// As one JSON object, block name to its records.
    pub fn to_json(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(n, r)| {
                    (
                        n.clone(),
                        Value::Array(r.iter().cloned().map(Value::Object).collect()),
                    )
                })
                .collect(),
        )
    }
}

impl std::ops::Index<&str> for Parsed {
    type Output = Vec<Record>;
    fn index(&self, block: &str) -> &Vec<Record> {
        self.get(block)
            .unwrap_or_else(|| panic!("no block {block:?}"))
    }
}

type Attrs = Vec<(String, String)>;

/// A block being read: its tag, the template line it opened on, its
/// attributes, its lines and its counts.
type Open = (String, usize, Attrs, Vec<Line>, Vec<(String, String)>);

fn attr<'a>(a: &'a Attrs, k: &str) -> Option<&'a String> {
    a.iter().find(|(n, _)| n == k).map(|(_, v)| v)
}

/// A template that would not compile, with the template line at fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    Word,
    Int,
    Number,
    Mac,
    Ip,
    Ipv4,
    Hex,
    Percent,
    Phrase,
    Rest,
}

#[derive(Debug, Clone, PartialEq)]
enum Filter {
    Upper,
    Lower,
    Scale(f64),
    /// The number of bits set: an antenna mask as a count of antennas.
    Bits,
    /// A Broadcom chanspec, `0x1804`, as its primary 20 MHz channel.
    Channel,
    /// A frequency in MHz, `5180`, as its channel number.
    Frequency,
    /// Every match of a repeated line kept, as a list, not just the first.
    Join,
    /// A fixed value in place of the matched text: the line says which
    /// kind of thing it is (an 802.11n rate is written `mcs index 15`).
    Set(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Seg {
    Lit(String),
    Ph {
        name: Option<String>,
        ty: Ty,
        filters: Vec<Filter>,
    },
}

#[derive(Debug, Clone, PartialEq)]
struct Line {
    /// Line of the template, for messages.
    at: usize,
    segs: Vec<Seg>,
    /// No placeholders: the next template line is tied to it.
    anchor: bool,
    /// Follows an anchor: matches only the input line after the anchor's.
    tied: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Block {
    Single(Vec<Line>),
    Group {
        name: String,
        lines: Vec<Line>,
    },
    Table {
        name: String,
        header: String,
        row: Line,
    },
    Log {
        name: String,
        lines: Vec<Line>,
        counts: Vec<(String, String)>,
    },
}

/// A compiled template.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    blocks: Vec<Block>,
    /// Each block's key field, (block, field), for whoever numbers records.
    pub keys: Vec<(String, String)>,
    /// The blocks that are counts, (count, field counted by), which add up
    /// across a window rather than being replaced by the latest reading.
    pub counts: Vec<(String, String)>,
}

fn err<T>(line: usize, message: impl Into<String>) -> Result<T, Error> {
    Err(Error {
        line,
        message: message.into(),
    })
}

/// `name="value"` pairs of a tag.
fn attrs(tag: &str, at: usize) -> Result<Attrs, Error> {
    let mut out = Attrs::new();
    let mut rest = tag;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return Ok(out);
        }
        let Some((k, v)) = rest.split_once('=') else {
            return err(
                at,
                format!("expected name=\"value\" in the tag, found {rest:?}"),
            );
        };
        let v = v.trim_start();
        let Some(v) = v.strip_prefix('"') else {
            return err(
                at,
                format!("the value of {} must be in double quotes", k.trim()),
            );
        };
        let Some(end) = v.find('"') else {
            return err(at, format!("the value of {} is not closed", k.trim()));
        };
        out.push((k.trim().to_string(), v[..end].to_string()));
        rest = &v[end + 1..];
    }
}

fn placeholder(body: &str, at: usize) -> Result<Seg, Error> {
    let mut parts = body.split('|').map(str::trim);
    let name = parts.next().unwrap_or_default();
    if name.is_empty() {
        return err(at, "a placeholder needs a name, or _ to discard");
    }
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return err(
            at,
            format!("placeholder name {name:?}: letters, digits and _ only"),
        );
    }
    let mut ty = Ty::Word;
    let mut filters = Vec::new();
    for p in parts {
        ty = match p {
            "word" => Ty::Word,
            "int" => Ty::Int,
            "number" => Ty::Number,
            "mac" => Ty::Mac,
            "ip" => Ty::Ip,
            "ipv4" => Ty::Ipv4,
            "hex" => Ty::Hex,
            "percent" => Ty::Percent,
            "phrase" => Ty::Phrase,
            "rest" => Ty::Rest,
            "upper" => {
                filters.push(Filter::Upper);
                continue;
            }
            "lower" => {
                filters.push(Filter::Lower);
                continue;
            }
            "bits" => {
                filters.push(Filter::Bits);
                continue;
            }
            "channel" => {
                filters.push(Filter::Channel);
                continue;
            }
            "frequency" => {
                filters.push(Filter::Frequency);
                continue;
            }
            "join" => {
                filters.push(Filter::Join);
                continue;
            }
            _ if p.starts_with("set(") && p.ends_with(')') => {
                filters.push(Filter::Set(p[4..p.len() - 1].trim().to_string()));
                continue;
            }
            _ => match p
                .strip_prefix("scale(")
                .and_then(|x| x.strip_suffix(')'))
                .and_then(|x| x.trim().parse::<f64>().ok())
            {
                Some(f) => {
                    filters.push(Filter::Scale(f));
                    continue;
                }
                None => {
                    return err(
                        at,
                        format!(
                            "unknown type or filter {p:?} (types: word int number mac ip ipv4 hex percent phrase rest; filters: upper lower scale(x) bits channel frequency join set(x))"
                        ),
                    )
                }
            },
        };
    }
    Ok(Seg::Ph {
        name: (name != "_").then(|| name.to_string()),
        ty,
        filters,
    })
}

fn line(text: &str, at: usize) -> Result<Line, Error> {
    let text = text.trim();
    let mut segs = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        if open > 0 {
            segs.push(Seg::Lit(rest[..open].to_string()));
        }
        let Some(close) = rest[open..].find("}}") else {
            return err(at, "a placeholder is opened with {{ and not closed with }}");
        };
        segs.push(placeholder(&rest[open + 2..open + close], at)?);
        rest = &rest[open + close + 2..];
    }
    if !rest.is_empty() {
        segs.push(Seg::Lit(rest.to_string()));
    }
    for w in segs.windows(2) {
        if let [Seg::Ph { ty: Ty::Rest, .. }, _] = w {
            return err(at, "nothing may follow a rest placeholder on its line");
        }
    }
    let anchor = segs.iter().all(|s| matches!(s, Seg::Lit(_)));
    Ok(Line {
        at,
        segs,
        anchor,
        tied: false,
    })
}

/// Marks each line that follows an anchor as tied to it.
fn tie(lines: &mut [Line]) {
    for i in 1..lines.len() {
        lines[i].tied = lines[i - 1].anchor;
    }
}

impl Template {
    /// Compiles template text.
    pub fn compile(text: &str) -> Result<Template, Error> {
        let mut blocks = Vec::new();
        let mut keys = Vec::new();
        let mut single = Vec::new();
        let mut open: Option<Open> = None;
        for (i, raw) in text.lines().enumerate() {
            let at = i + 1;
            let t = raw.trim();
            if t.is_empty() || t.starts_with("##") {
                continue;
            }
            if let Some(tag) = t.strip_prefix("</") {
                let kind = tag.trim_end_matches('>').trim();
                let Some((open_kind, open_at, a, mut lines, counts)) = open.take() else {
                    return err(at, format!("</{kind}> closes nothing"));
                };
                if kind != open_kind {
                    return err(
                        at,
                        format!("</{kind}> closes the <{open_kind}> of line {open_at}"),
                    );
                }
                if lines.is_empty() {
                    return err(open_at, format!("<{kind}> holds no lines"));
                }
                let Some(name) = attr(&a, "name").cloned() else {
                    return err(open_at, format!("<{kind}> needs a name"));
                };
                if let Some(k) = attr(&a, "key") {
                    keys.push((name.clone(), k.clone()));
                }
                tie(&mut lines);
                blocks.push(match kind {
                    "group" => Block::Group { name, lines },
                    "table" => {
                        let Some(header) = attr(&a, "header").cloned() else {
                            return err(
                                open_at,
                                "<table> needs header=\"..\", text from its header line",
                            );
                        };
                        if lines.len() != 1 {
                            return err(open_at, "<table> holds exactly one line: the row");
                        }
                        Block::Table {
                            name,
                            header,
                            row: lines.remove(0),
                        }
                    }
                    _ => Block::Log {
                        name,
                        lines,
                        counts,
                    },
                });
                continue;
            }
            if let Some(tag) = t.strip_prefix("<count") {
                let Some((_, _, _, _, counts)) = open.as_mut().filter(|o| o.0 == "log") else {
                    return err(at, "<count/> belongs inside a <log>");
                };
                let a = attrs(tag.trim_end_matches("/>").trim_end_matches('>'), at)?;
                match (attr(&a, "name"), attr(&a, "by")) {
                    (Some(n), Some(b)) => counts.push((n.clone(), b.clone())),
                    _ => return err(at, "<count/> needs name=\"..\" and by=\"..\""),
                }
                continue;
            }
            if let Some(kind) = ["group", "table", "log"]
                .into_iter()
                .find(|k| t.starts_with(&format!("<{k}")) && t.ends_with('>'))
            {
                if let Some((k, a, ..)) = &open {
                    return err(at, format!("<{kind}> inside the <{k}> of line {a}"));
                }
                let a = attrs(&t[1 + kind.len()..t.len() - 1], at)?;
                open = Some((kind.to_string(), at, a, Vec::new(), Vec::new()));
                continue;
            }
            let l = line(raw, at)?;
            match open.as_mut() {
                Some((_, _, _, lines, _)) => lines.push(l),
                None => single.push(l),
            }
        }
        if let Some((kind, at, ..)) = open {
            return err(at, format!("<{kind}> is not closed"));
        }
        if !single.is_empty() {
            tie(&mut single);
            blocks.insert(0, Block::Single(single));
        }
        if blocks.is_empty() {
            return err(1, "the template has no lines");
        }
        let counts = blocks
            .iter()
            .flat_map(|b| match b {
                Block::Log { counts, .. } => counts.clone(),
                _ => Vec::new(),
            })
            .collect();
        Ok(Template {
            blocks,
            keys,
            counts,
        })
    }

    /// Matches `input` and returns its records by block name. A block that
    /// matched nothing has no entry.
    pub fn parse(&self, input: &str) -> Parsed {
        let lines: Vec<&str> = input.lines().map(str::trim).collect();
        let mut out = Parsed::default();
        for b in &self.blocks {
            match b {
                Block::Single(tl) => {
                    let mut rec = Record::new();
                    fill(tl, &lines, &mut |_, r| merge(&mut rec, r));
                    if !rec.is_empty() {
                        out.insert("record".into(), vec![rec]);
                    }
                }
                Block::Group { name, lines: tl } => {
                    let mut recs: Vec<Record> = Vec::new();
                    let mut prev_anchor: Option<usize> = None;
                    for l in &lines {
                        let mut matched_anchor = None;
                        if let Some(r) = match_line(&tl[0].segs, l) {
                            recs.push(r);
                            matched_anchor = tl[0].anchor.then_some(0);
                        } else if let Some(cur) = recs.last_mut() {
                            for (j, t) in tl.iter().enumerate().skip(1) {
                                if t.tied && prev_anchor != Some(j - 1) {
                                    continue;
                                }
                                if let Some(r) = match_line(&t.segs, l) {
                                    merge(cur, r);
                                    if t.anchor {
                                        matched_anchor = Some(j);
                                    }
                                    break;
                                }
                            }
                        }
                        prev_anchor = matched_anchor;
                    }
                    if !recs.is_empty() {
                        out.insert(name.clone(), recs);
                    }
                }
                Block::Table { name, header, row } => {
                    let mut recs = Vec::new();
                    let mut inside = false;
                    for l in &lines {
                        if !inside {
                            inside = squash(l).contains(&squash(header));
                            continue;
                        }
                        if l.is_empty() {
                            continue;
                        }
                        match match_line(&row.segs, l) {
                            Some(r) => recs.push(r),
                            None => break,
                        }
                    }
                    if !recs.is_empty() {
                        out.insert(name.clone(), recs);
                    }
                }
                Block::Log {
                    name,
                    lines: tl,
                    counts,
                } => {
                    let mut recs = Vec::new();
                    for l in &lines {
                        if let Some(r) = tl.iter().find_map(|t| match_line(&t.segs, l)) {
                            recs.push(r);
                        }
                    }
                    for (cname, by) in counts {
                        let mut n: Vec<(String, u64)> = Vec::new();
                        for r in &recs {
                            if let Some(v) = r.get(by) {
                                let k = text(v);
                                match n.iter_mut().find(|(x, _)| *x == k) {
                                    Some((_, c)) => *c += 1,
                                    None => n.push((k, 1)),
                                }
                            }
                        }
                        let crecs: Vec<Record> = n
                            .into_iter()
                            .map(|(k, c)| {
                                let mut r = Record::new();
                                r.insert(by.clone(), Value::String(k));
                                r.insert(cname.clone(), Value::from(c));
                                r
                            })
                            .collect();
                        if !crecs.is_empty() {
                            out.insert(cname.clone(), crecs);
                        }
                    }
                    if !recs.is_empty() {
                        out.insert(name.clone(), recs);
                    }
                }
            }
        }
        out
    }
}

/// Matches each input line against the template lines, honouring anchors,
/// and hands every match to `found`.
fn fill(tl: &[Line], lines: &[&str], found: &mut dyn FnMut(usize, Record)) {
    let mut prev_anchor: Option<usize> = None;
    for l in lines {
        let mut matched_anchor = None;
        for (j, t) in tl.iter().enumerate() {
            if t.tied && (j == 0 || prev_anchor != Some(j - 1)) {
                continue;
            }
            if let Some(r) = match_line(&t.segs, l) {
                found(j, r);
                if t.anchor {
                    matched_anchor = Some(j);
                }
                break;
            }
        }
        prev_anchor = matched_anchor;
    }
}

/// Adds the fields of `from` that `to` does not have: first value wins,
/// except a list (a `join` placeholder), which gathers every match.
fn merge(to: &mut Record, from: Record) {
    for (k, v) in from {
        match (to.get_mut(&k), v) {
            (Some(Value::Array(have)), Value::Array(more)) => have.extend(more),
            (Some(_), _) => {}
            (None, v) => {
                to.insert(k, v);
            }
        }
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Whitespace runs collapsed to one space.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Matches one input line, already trimmed, against a template line.
fn match_line(segs: &[Seg], input: &str) -> Option<Record> {
    let mut rec = Record::new();
    if step(segs, input.as_bytes(), 0, &mut rec) {
        Some(rec)
    } else {
        None
    }
}

fn step(segs: &[Seg], s: &[u8], pos: usize, rec: &mut Record) -> bool {
    let Some((first, rest)) = segs.split_first() else {
        // The whole line must be used, trailing whitespace aside.
        return s[pos..].iter().all(u8::is_ascii_whitespace);
    };
    match first {
        Seg::Lit(lit) => match literal(lit.as_bytes(), s, pos) {
            Some(p) => step(rest, s, p, rec),
            None => false,
        },
        Seg::Ph { name, ty, filters } => {
            for end in candidates(*ty, s, pos) {
                let Ok(raw) = std::str::from_utf8(&s[pos..end]) else {
                    continue;
                };
                let Some(v) = value(*ty, raw, filters) else {
                    continue;
                };
                let mark = rec.len();
                if step(rest, s, end, rec) {
                    if let Some(n) = name {
                        rec.insert(n.clone(), v);
                    }
                    return true;
                }
                debug_assert_eq!(mark, rec.len());
            }
            false
        }
    }
}

/// Matches literal text at `pos`: a run of whitespace in the template
/// matches one or more in the input. Returns the position after it.
fn literal(lit: &[u8], s: &[u8], mut pos: usize) -> Option<usize> {
    let mut i = 0;
    while i < lit.len() {
        if lit[i].is_ascii_whitespace() {
            while i < lit.len() && lit[i].is_ascii_whitespace() {
                i += 1;
            }
            let start = pos;
            while pos < s.len() && s[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos == start {
                return None;
            }
            continue;
        }
        if pos >= s.len() || s[pos] != lit[i] {
            return None;
        }
        pos += 1;
        i += 1;
    }
    Some(pos)
}

/// Where a placeholder of `ty` starting at `pos` may end, most likely
/// first: longest first for a token, shortest first for a phrase.
fn candidates(ty: Ty, s: &[u8], pos: usize) -> Vec<usize> {
    let class = |b: u8| -> bool {
        match ty {
            Ty::Int => b.is_ascii_digit() || b == b'-' || b == b'+',
            Ty::Number | Ty::Percent => b.is_ascii_digit() || b"-+.%".contains(&b),
            Ty::Mac => b.is_ascii_hexdigit() || b == b':' || b == b'-',
            Ty::Ip => b.is_ascii_hexdigit() || b == b':' || b == b'.',
            Ty::Ipv4 => b.is_ascii_digit() || b == b'.',
            Ty::Hex => b.is_ascii_hexdigit() || b == b'x' || b == b'X',
            Ty::Word => !b.is_ascii_whitespace(),
            Ty::Phrase | Ty::Rest => true,
        }
    };
    match ty {
        Ty::Rest => {
            let end = s.len();
            if end > pos {
                vec![end]
            } else {
                vec![]
            }
        }
        Ty::Phrase => (pos + 1..=s.len()).collect(),
        Ty::Mac => {
            let end = pos + 17;
            if end <= s.len() && s[pos..end].iter().all(|&b| class(b)) {
                vec![end]
            } else {
                vec![]
            }
        }
        _ => {
            let mut end = pos;
            while end < s.len() && class(s[end]) {
                end += 1;
            }
            (pos + 1..=end).rev().collect()
        }
    }
}

/// A plain decimal, `-12.5`: no exponent, no special values. The
/// standard library's float parser handles every form there is and costs
/// kilobytes; command output prints this one.
fn decimal(s: &str) -> Option<f64> {
    let (neg, s) = match s.as_bytes().first()? {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if int.is_empty() && frac.is_empty() {
        return None;
    }
    let digits = |d: &str| d.bytes().all(|b| b.is_ascii_digit());
    if !digits(int) || !digits(frac) || int.len() + frac.len() > 18 {
        return None;
    }
    let mut m: u64 = 0;
    for b in int.bytes().chain(frac.bytes()) {
        m = m * 10 + u64::from(b - b'0');
    }
    let v = m as f64 / 10f64.powi(frac.len() as i32);
    Some(if neg { -v } else { v })
}

/// The primary 20 MHz channel of a Broadcom chanspec in hex. The low byte
/// is the channel at the middle of the width, and the sideband says which
/// 20 MHz of it is the primary, counted from the lowest. The layout is the
/// Linux kernel's `BRCMU_CHSPEC_D11AC_*` (brcmu_d11.h). A width it does
/// not cover (80+80) is none rather than a wrong channel.
fn primary_channel(chanspec: &str) -> Option<u64> {
    let digits = chanspec.trim_start_matches("0x").trim_start_matches("0X");
    let c = u16::from_str_radix(digits, 16).ok()?;
    let twenties: i32 = match c & 0x3800 {
        0x1000 => 1,
        0x1800 => 2,
        0x2000 => 4,
        0x2800 => 8,
        _ => return None,
    };
    let sideband = i32::from((c & 0x0700) >> 8);
    if sideband >= twenties {
        return None;
    }
    let channel = i32::from(c & 0xff) - 2 * (twenties - 1) + 4 * sideband;
    u64::try_from(channel).ok().filter(|n| *n > 0)
}

/// A scaled number: whole when scaling leaves it whole (Mbit/s to kbps),
/// and without the noise binary fractions add to a decimal otherwise.
fn scaled(v: f64) -> Option<Value> {
    let v = (v * 1e6).round() / 1e6;
    if v.fract() == 0.0 && v.abs() < 9e15 {
        return Some(Value::from(v as i64));
    }
    Some(Value::Number(Number::from_f64(v)?))
}

/// The channel a centre frequency in MHz is, by IEEE 802.11's numbering
/// of the 2.4, 5 and 6 GHz bands: 2412 is 1, 5180 is 36, 5955 is 1 again.
/// A frequency that is no channel's is none rather than a wrong channel.
fn frequency_channel(mhz: u64) -> Option<u64> {
    let channel = match mhz {
        2484 => return Some(14),
        2412..=2472 => (mhz - 2407, 5),
        5180..=5885 => (mhz - 5000, 5),
        5955..=7115 => (mhz - 5950, 5),
        _ => return None,
    };
    (channel.0 % channel.1 == 0).then_some(channel.0 / channel.1)
}

/// The value of a placeholder's text, or none when it is not of its type.
fn value(ty: Ty, raw: &str, filters: &[Filter]) -> Option<Value> {
    let mut v = match ty {
        Ty::Int => Value::from(raw.parse::<i64>().ok()?),
        Ty::Number => Value::Number(Number::from_f64(decimal(raw)?)?),
        Ty::Percent => Value::Number(Number::from_f64(decimal(
            raw.strip_suffix('%').unwrap_or(raw),
        )?)?),
        Ty::Mac => {
            let b = raw.as_bytes();
            let sep = b[2];
            if !(sep == b':' || sep == b'-')
                || (0..6)
                    .any(|i| !b[i * 3].is_ascii_hexdigit() || !b[i * 3 + 1].is_ascii_hexdigit())
                || (1..6).any(|i| b[i * 3 - 1] != sep)
            {
                return None;
            }
            Value::String(raw.to_ascii_lowercase().replace('-', ":"))
        }
        Ty::Hex => {
            let h = raw
                .strip_prefix("0x")
                .or_else(|| raw.strip_prefix("0X"))
                .unwrap_or(raw);
            if h.is_empty() || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            Value::String(raw.to_string())
        }
        Ty::Ip => {
            if raw.parse::<std::net::IpAddr>().is_err() {
                return None;
            }
            Value::String(raw.to_string())
        }
        Ty::Ipv4 => {
            if raw.parse::<std::net::Ipv4Addr>().is_err() {
                return None;
            }
            Value::String(raw.to_string())
        }
        Ty::Rest | Ty::Phrase => Value::String(raw.trim().to_string()),
        Ty::Word => Value::String(raw.to_string()),
    };
    for f in filters {
        v = match (f, v) {
            (Filter::Upper, Value::String(s)) => Value::String(s.to_uppercase()),
            (Filter::Lower, Value::String(s)) => Value::String(s.to_lowercase()),
            (Filter::Scale(k), Value::Number(n)) => scaled(n.as_f64()? * k)?,
            (Filter::Bits, Value::Number(n)) => Value::from(n.as_u64()?.count_ones()),
            (Filter::Channel, Value::String(s)) => Value::from(primary_channel(&s)?),
            (Filter::Frequency, Value::Number(n)) => Value::from(frequency_channel(n.as_u64()?)?),
            (Filter::Join, v) => Value::Array(vec![v]),
            // A width or a count is set as the number it reads as.
            (Filter::Set(x), _) => match x.parse::<i64>() {
                Ok(n) => Value::from(n),
                Err(_) => Value::String(x.clone()),
            },
            (_, other) => other,
        };
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const STA: &str = include_str!("../../packs/broadcom-wl/samples/sta.txt");
    const AIRTIME: &str = include_str!("../../packs/broadcom-wl/samples/airtime.txt");
    const CHANIM: &str = include_str!("../../packs/broadcom-wl/samples/chanim.txt");

    #[test]
    fn a_frequency_is_its_channel() {
        for (mhz, channel) in [
            (2412, 1),
            (2472, 13),
            (2484, 14),
            (5180, 36),
            (5745, 149),
            (5955, 1),
            (6115, 33),
        ] {
            assert_eq!(frequency_channel(mhz), Some(channel), "{mhz} MHz");
        }
        for mhz in [0, 2400, 2414, 5000, 5182, 9000] {
            assert_eq!(frequency_channel(mhz), None, "{mhz} MHz is no channel");
        }
        let t = Template::compile("frequency: {{ channel | int | frequency }} MHz").unwrap();
        let p = t.parse("\tfrequency:\t\t\t5180 MHz\n");
        assert_eq!(p["record"][0]["channel"], json!(36));
    }

    #[test]
    fn a_scaled_number_is_whole_when_it_can_be_and_a_set_one_is_a_number() {
        let t = Template::compile(
            "tx bitrate: {{ kbps | number | scale(1000) }} {{ mode | set(HE) }} {{ width | set(20) }} {{ mcs | int }}\ninactive time: {{ idle_s | int | scale(0.001) }} ms",
        )
        .unwrap();
        let p = t.parse("tx bitrate: 172.0 MBit/s HE-MCS 7\ninactive time: 11838 ms\n");
        let r = &p["record"][0];
        assert_eq!(r["kbps"], json!(172000));
        assert_eq!(r["mode"], json!("HE"));
        assert_eq!(r["width"], json!(20));
        assert_eq!(r["idle_s"], json!(11.838));
    }

    #[test]
    fn a_chanspec_is_its_primary_channel() {
        for (spec, channel) in [
            ("0x1001", Some(1)),
            ("0x100b", Some(11)),
            // 40 MHz around channel 4: 2 is the lower half, 6 the upper.
            ("0x1804", Some(2)),
            ("0x1904", Some(6)),
            ("0xd024", Some(36)),
            // 80 MHz around channel 42.
            ("0xe02a", Some(36)),
            ("0xe12a", Some(40)),
            ("0xe22a", Some(44)),
            ("0xe32a", Some(48)),
            // 160 MHz around channel 50.
            ("0xe832", Some(36)),
            ("0xef32", Some(64)),
            // 80+80, a sideband the width has no room for, and no channel.
            ("0xf02a", None),
            ("0x1204", None),
            ("0x1000", None),
            ("zz", None),
        ] {
            assert_eq!(primary_channel(spec), channel, "{spec}");
        }
    }
    const DFS: &str = include_str!("../../packs/broadcom-wl/samples/dfs.txt");
    const ACS: &str = include_str!("../../packs/broadcom-wl/samples/acs.txt");
    const SYSLOG: &str = include_str!("../../packs/broadcom-wl/samples/syslog.txt");

    const STA_TPL: &str = r#"
<group name="station" key="mac">
[VER {{ _ }}] STA {{ mac | mac }}:
chanspec {{ chanspec }} ({{ _ }})
idle {{ idle_s | int }} seconds
in network {{ connected_s | int }} seconds
auth: {{ auth }}
tx total bytes: {{ tx_bytes | int }}
rx data bytes: {{ rx_bytes | int }}
rate of last tx pkt: {{ tx_rate_kbps | int }} kbps - {{ _ }} kbps
rate of last rx pkt: {{ rx_rate_kbps | int }} kbps
tx pkts retries: {{ retries | int }}
smoothed rssi: {{ signal_dbm | int }}
tx nrate
{{ mode | upper }} mcs {{ mcs | int }} Nss {{ nss | int }} {{ _ | rest }}
link bandwidth = {{ bandwidth_mhz | int }} MHZ
Frequency Bands Supported: {{ bands | rest }}
</group>
"#;

    fn get<'a>(p: &'a Parsed, block: &str, i: usize) -> &'a Record {
        &p[block][i]
    }

    #[test]
    fn a_group_is_a_record_per_station() {
        let t = Template::compile(STA_TPL).unwrap();
        assert_eq!(t.keys, [("station".to_string(), "mac".to_string())]);
        let p = t.parse(STA);
        assert_eq!(p["station"].len(), 3);
        let a = get(&p, "station", 0);
        assert_eq!(a["mac"], json!("02:00:00:00:00:01"));
        assert_eq!(a["chanspec"], json!("100/80"));
        assert_eq!(a["signal_dbm"], json!(-81));
        assert_eq!(a["tx_rate_kbps"], json!(1134230));
        assert_eq!(a["mode"], json!("HE"));
        assert_eq!((&a["mcs"], &a["nss"]), (&json!(11), &json!(2)));
        assert_eq!(a["bands"], json!("5G"));
        let b = get(&p, "station", 1);
        assert_eq!(b["mode"], json!("EHT"));
        assert_eq!(b["retries"], json!(3769));
        assert_eq!(b["bands"], json!("2.4G 5G 6G"));
    }

    // The line after "tx nrate" is the transmit rate. When it is in a form
    // the template does not describe, the receive rate after "rx nrate"
    // must not be taken for it.
    #[test]
    fn an_anchored_line_only_matches_straight_after_its_anchor() {
        let p = Template::compile(STA_TPL).unwrap().parse(STA);
        let c = get(&p, "station", 2);
        assert_eq!(c["signal_dbm"], json!(-70));
        assert!(c.get("mode").is_none(), "took the receive rate: {c:?}");
        assert_eq!(c["bandwidth_mhz"], json!(20));
    }

    #[test]
    fn a_table_is_a_record_per_row_until_the_rows_end() {
        let t = Template::compile(
            r#"<table name="airtime" key="mac" header="Station Address">
{{ mac | mac }} {{ phy_mbps | number }} {{ data_mbps | number }} {{ air_use | percent }} {{ data_use | percent }} {{ retries | percent }} {{ _ | rest }}
</table>"#,
        )
        .unwrap();
        let p = t.parse(AIRTIME);
        assert_eq!(p["airtime"].len(), 3, "the (overall) line ends the table");
        let r = get(&p, "airtime", 1);
        assert_eq!(r["mac"], json!("02:00:00:00:00:02"));
        assert_eq!(r["air_use"], json!(3.1));
        assert_eq!(r["retries"], json!(2.5));
    }

    #[test]
    fn a_table_by_column_position() {
        let t = Template::compile(
            r#"<table name="chanim" header="chspec">
{{ chanspec }} {{ tx | int }} {{ inbss | int }} {{ obss | int }} {{ nocat | int }} {{ nopkt | int }} {{ doze | int }} {{ txop | int }} {{ goodtx | int }} {{ badtx | int }} {{ glitch | int }} {{ badplcp | int }} {{ noise_dbm | int }} {{ idle | int }} {{ busy | int }} {{ _ | rest }}
</table>"#,
        )
        .unwrap();
        let r = &t.parse(CHANIM)["chanim"][0];
        assert_eq!(r["chanspec"], json!("100/80"));
        assert_eq!((&r["busy"], &r["noise_dbm"]), (&json!(3), &json!(-93)));
    }

    #[test]
    fn a_phrase_runs_to_the_next_literal() {
        let t = Template::compile(
            r#"<group name="dfs" key="sub">
@{{ sub | int }}: state: {{ state | phrase }}, time elapsed: {{ elapsed_ms | int }}ms, chanspec: {{ chanspec | phrase }}, chanspec last cleared: {{ cleared | phrase }}, sub type: {{ _ }}
</group>"#,
        )
        .unwrap();
        let p = t.parse(DFS);
        assert_eq!(p["dfs"].len(), 2);
        let r = get(&p, "dfs", 0);
        assert_eq!(r["state"], json!("In-Service Monitoring(ISM)"));
        assert_eq!(r["chanspec"], json!("104/80 (0xE16A)"));
        let idle = get(&p, "dfs", 1);
        assert_eq!(
            (&idle["state"], &idle["chanspec"]),
            (&json!("IDLE"), &json!("none"))
        );
        assert_eq!(idle["cleared"], json!("52/80 (0xE03A)"));
    }

    #[test]
    fn a_table_after_a_section_heading() {
        let t = Template::compile(
            r#"<table name="channel_change" header="ACS-Trigger">
{{ ticks | int }} {{ at | int }} {{ trigger }} {{ chanspec }} {{ bg_noise | int }} {{ cca | int }} {{ idle | int }}
</table>"#,
        )
        .unwrap();
        let p = t.parse(ACS);
        let rows = &p["channel_change"];
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[5]["chanspec"], json!("100/80"));
        assert_eq!(rows[5]["trigger"], json!("TXOP"));
        assert_eq!(rows[5]["at"], json!(1797246545));
    }

    #[test]
    fn a_log_is_a_record_per_matching_line_and_counts_by_a_field() {
        let t = Template::compile(
            r#"<log name="disassoc">
{{ at }} {{ _ }} hostapd: {{ _ }} {{ iface }}: STA {{ mac | mac }} IEEE 802.11: disassociated
<count name="disassociations" by="mac"/>
</log>"#,
        )
        .unwrap();
        let p = t.parse(SYSLOG);
        assert_eq!(p["disassoc"].len(), 5);
        assert_eq!(p["disassoc"][0]["iface"], json!("wl1.2"));
        let c = &p["disassociations"];
        assert_eq!(c.len(), 2);
        let n = |mac: &str| {
            c.iter()
                .find(|r| r["mac"] == json!(mac))
                .map(|r| r["disassociations"].clone())
        };
        assert_eq!(n("02:00:00:00:00:09"), Some(json!(4)));
        assert_eq!(n("02:00:00:00:00:01"), Some(json!(1)));
    }

    #[test]
    fn lines_outside_a_block_make_one_record() {
        let t =
            Template::compile("acsd version: {{ version | int }}\nacsd ticks: {{ ticks | int }}")
                .unwrap();
        let r = &t.parse(ACS)["record"][0];
        assert_eq!((&r["version"], &r["ticks"]), (&json!(2), &json!(42804)));
    }

    #[test]
    fn filters_change_the_value() {
        let t = Template::compile(
            "rate of last tx pkt: {{ mbps | number | scale(0.001) }} kbps - {{ _ }} kbps",
        )
        .unwrap();
        let r = &t.parse(STA)["record"][0];
        assert_eq!(r["mbps"], json!(1134.23));
    }

    #[test]
    fn bits_counts_an_antenna_mask_and_join_keeps_every_repeat() {
        let t = Template::compile("{{ n | int | bits }} ({{ _ }})").unwrap();
        assert_eq!(t.parse("15 (0xf)")["record"][0]["n"], json!(4));
        let t = Template::compile(
            "<group name=\"s\" key=\"mac\">\nSTA {{ mac | mac }}:\nOUI[{{ _ }}] {{ oui | join }}\n</group>",
        )
        .unwrap();
        let p = t.parse(
            "STA 02:00:00:00:00:01:\nOUI[0] 00:50:F2\nOUI[1] 00:0C:E7\nSTA 02:00:00:00:00:02:\n",
        );
        assert_eq!(p["s"][0]["oui"], json!(["00:50:F2", "00:0C:E7"]));
        assert!(p["s"][1].get("oui").is_none());
    }

    #[test]
    fn set_names_what_the_line_says_it_is() {
        let t = Template::compile(
            "{{ mode | set(HT) }} index {{ mcs | int }} stf mode {{ _ }} {{ _ | rest }}",
        )
        .unwrap();
        let r = &t.parse("mcs index 15 stf mode 3 auto")["record"][0];
        assert_eq!(
            (r["mode"].clone(), r["mcs"].clone()),
            (json!("HT"), json!(15))
        );
    }

    #[test]
    fn a_bad_template_says_which_line_and_why() {
        for (tpl, line, says) in [
            ("ok\n{{ x | intt }}", 2, "unknown type or filter"),
            ("{{ x ", 1, "not closed"),
            ("<group name=\"a\">\nx {{ y }}\n", 1, "not closed"),
            (
                "<table name=\"t\" header=\"h\">\n{{ a }}\n{{ b }}\n</table>",
                1,
                "exactly one line",
            ),
            ("{{ x | rest }} more", 1, "nothing may follow"),
            ("</log>", 1, "closes nothing"),
            ("<count name=\"c\" by=\"m\"/>", 1, "inside a <log>"),
        ] {
            let e = Template::compile(tpl).unwrap_err();
            assert_eq!(e.line, line, "{tpl:?}: {e}");
            assert!(e.message.contains(says), "{tpl:?}: {e}");
        }
    }

    #[test]
    fn decimals() {
        assert_eq!(decimal("960.7"), Some(960.7));
        assert_eq!(decimal("-0.5"), Some(-0.5));
        assert_eq!(decimal("12"), Some(12.0));
        for bad in ["", ".", "1.2.3", "1e5", "abc", "-"] {
            assert_eq!(decimal(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_mac_must_be_a_mac() {
        let t = Template::compile("STA {{ m | mac }}").unwrap();
        assert!(t.parse("STA 02:00:00:00:00:0g").is_empty());
        assert_eq!(
            t.parse("STA 02-00-00-AA-BB-CC")["record"][0]["m"],
            json!("02:00:00:aa:bb:cc")
        );
    }
}
