//! A pack's collection file: a cpecontainers recipe
//! (cpecontainers/guides/formats.md, "The recipe"), plus `follow` for logs.
//!
//! ```text
//! cpecontainers-recipe 1
//! name broadcom-wl
//! each RADIO match /sys/class/net/wl[0-9] 4
//! run chanim.${RADIO} 15 5 wl -i ${RADIO} chanim_stats
//! read loadavg 60 /proc/loadavg
//! follow syslog 15 /var/log/messages
//! limit 65536
//! ```
//!
//! `expand` turns the lines into concrete items by substituting each
//! `each` variable's values. A substituted value is refused if it holds
//! anything but letters, digits and `._-`, and a line is refused if a
//! shell metacharacter is left in it after substitution: nothing here is
//! ever passed to a shell, and the refusals keep it that way for anyone who
//! copies a recipe elsewhere.

use std::path::Path;

/// What one item does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Run a program with arguments.
    Run { argv: Vec<String>, timeout_s: u64 },
    /// Read a whole file.
    Read { path: String },
    /// Read what a file gained since the last read.
    Follow { path: String },
}

/// One concrete collection item, variables substituted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Its ID, `chanim.wl0`; the template is the part before the first dot.
    pub id: String,
    pub every_s: u64,
    pub action: Action,
    /// The `each` values this item was made with, `[("RADIO", "wl0")]`.
    pub vars: Vec<(String, String)>,
    /// From a line marked `optional`: one that may have nothing to read
    /// on a given gateway (a port with no link has no speed), so its
    /// failing is not reported as a failed item.
    pub optional: bool,
}

impl Item {
    /// The template that parses this item's output.
    pub fn template(&self) -> &str {
        self.id.split('.').next().unwrap_or(&self.id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Each {
    List(Vec<String>),
    Match { glob: String, part: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    Each(String, Each),
    Item {
        id: String,
        every_s: u64,
        kind: &'static str,
        rest: Vec<String>,
        timeout_s: u64,
        optional: bool,
    },
    /// Where another pack's lines begin, in a recipe merged from several.
    Pack,
}

/// A parsed recipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub name: String,
    /// The most output kept from one item.
    pub limit: usize,
    lines: Vec<Line>,
}

/// Bytes kept from one item when the recipe sets no `limit`.
pub const DEFAULT_LIMIT: usize = 65_536;

fn bad(n: usize, m: impl Into<String>) -> String {
    format!("recipe line {n}: {}", m.into())
}

fn secs(s: &str, n: usize, what: &str) -> Result<u64, String> {
    match s.parse::<u64>() {
        Ok(v) if (1..=86_400).contains(&v) => Ok(v),
        _ => Err(bad(
            n,
            format!("{what} must be seconds from 1 to 86400, got {s:?}"),
        )),
    }
}

impl Recipe {
    /// Appends another recipe's lines, so two packs collect as one: named
    /// for both, with the larger limit. Each keeps its own variables: two
    /// chipsets' packs both have a RADIO, found in different places, and
    /// one's radios are not the other's.
    pub fn merge(&mut self, other: Recipe) {
        self.name = format!("{}+{}", self.name, other.name);
        self.limit = self.limit.max(other.limit);
        self.lines.push(Line::Pack);
        self.lines.extend(other.lines);
    }

    pub fn parse(text: &str) -> Result<Recipe, String> {
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, l.trim()))
            .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'));
        match lines.next() {
            Some((_, "cpecontainers-recipe 1")) => {}
            _ => return Err("a recipe starts with the line: cpecontainers-recipe 1".into()),
        }
        let mut r = Recipe {
            name: String::new(),
            limit: DEFAULT_LIMIT,
            lines: Vec::new(),
        };
        for (n, l) in lines {
            let w: Vec<&str> = l.split_whitespace().collect();
            let (optional, w) = match w.split_first() {
                Some((&"optional", rest)) => (true, rest.to_vec()),
                _ => (false, w),
            };
            if optional && !matches!(w.first(), Some(&"run" | &"read" | &"follow")) {
                return Err(bad(n, "optional marks a run, read or follow line"));
            }
            match w.as_slice() {
                ["name", name] => r.name = (*name).to_string(),
                ["limit", b] => {
                    r.limit = b
                        .parse()
                        .ok()
                        .filter(|v| (1..=1 << 20).contains(v))
                        .ok_or_else(|| bad(n, "limit must be bytes from 1 to 1048576"))?
                }
                ["each", var, "list", words @ ..] if !words.is_empty() => r.lines.push(Line::Each(
                    (*var).to_string(),
                    Each::List(words.iter().map(|s| s.to_string()).collect()),
                )),
                ["each", var, "match", glob, part] => r.lines.push(Line::Each(
                    (*var).to_string(),
                    Each::Match {
                        glob: (*glob).to_string(),
                        part: part
                            .parse()
                            .map_err(|_| bad(n, "the part must be a number"))?,
                    },
                )),
                ["run", id, every, timeout, cmd @ ..] if !cmd.is_empty() => {
                    r.lines.push(Line::Item {
                        id: (*id).to_string(),
                        every_s: secs(every, n, "every")?,
                        kind: "run",
                        rest: cmd.iter().map(|s| s.to_string()).collect(),
                        timeout_s: secs(timeout, n, "the timeout")?,
                        optional,
                    })
                }
                [kind @ ("read" | "follow"), id, every, path] => r.lines.push(Line::Item {
                    id: (*id).to_string(),
                    every_s: secs(every, n, "every")?,
                    kind: if *kind == "read" { "read" } else { "follow" },
                    rest: vec![(*path).to_string()],
                    timeout_s: 0,
                    optional,
                }),
                _ => {
                    return Err(bad(
                        n,
                        format!("not a recipe line: {l:?} (name, limit, each, run, read, follow)"),
                    ))
                }
            }
        }
        if r.name.is_empty() {
            return Err("a recipe needs a name line".into());
        }
        Ok(r)
    }

    /// The item a gateway calls `id`, from the line that makes such an ID:
    /// `link.${IF}` makes `link.eth0`, with IF being eth0. Its action only
    /// says which kind it is, since it ran on the gateway.
    #[cfg(feature = "receiver")]
    pub fn item(&self, id: &str) -> Option<Item> {
        self.lines.iter().find_map(|l| {
            let Line::Item {
                id: made,
                kind,
                optional,
                ..
            } = l
            else {
                return None;
            };
            let vars = match made.split_once("${") {
                None if made == id => Vec::new(),
                None => return None,
                Some((before, rest)) => {
                    let (var, after) = rest.split_once('}')?;
                    let v = id.strip_prefix(before)?.strip_suffix(after)?;
                    if v.is_empty() {
                        return None;
                    }
                    vec![(var.to_string(), v.to_string())]
                }
            };
            let action = if *kind == "run" {
                Action::Run {
                    argv: Vec::new(),
                    timeout_s: 0,
                }
            } else {
                Action::Read {
                    path: String::new(),
                }
            };
            Some(Item {
                id: id.to_string(),
                every_s: 0,
                action,
                vars,
                optional: *optional,
            })
        })
    }

    /// The concrete items, each variable's values found now (an `each
    /// match` lists the filesystem).
    pub fn expand(&self) -> Result<Vec<Item>, String> {
        let mut out = Vec::new();
        for pack in self.lines.split(|l| *l == Line::Pack) {
            out.extend(expand(pack)?);
        }
        Ok(out)
    }
}

/// The items of one pack's lines, for the values its variables have now.
fn expand(lines: &[Line]) -> Result<Vec<Item>, String> {
    let mut vars: Vec<(String, Vec<String>)> = Vec::new();
    for l in lines {
        if let Line::Each(var, e) = l {
            let vals = match e {
                Each::List(w) => w.clone(),
                Each::Match { glob, part } => matches(glob, *part),
            };
            for v in &vals {
                if v.is_empty()
                    || !v
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                {
                    return Err(format!("each {var}: refusing the value {v:?}"));
                }
            }
            vars.push((var.clone(), vals));
        }
    }
    let mut out = Vec::new();
    for l in lines {
        let Line::Item {
            id,
            every_s,
            kind,
            rest,
            timeout_s,
            optional,
        } = l
        else {
            continue;
        };
        // The variables this line uses, and every combination of their
        // values; a variable with no values makes no items.
        let used: Vec<&(String, Vec<String>)> = vars
            .iter()
            .filter(|(v, _)| {
                let t = format!("${{{v}}}");
                id.contains(&t) || rest.iter().any(|a| a.contains(&t))
            })
            .collect();
        let mut combos: Vec<Vec<(String, String)>> = vec![Vec::new()];
        for (v, vals) in &used {
            combos = combos
                .into_iter()
                .flat_map(|c| {
                    vals.iter().map(move |x| {
                        let mut c = c.clone();
                        c.push((v.clone(), x.clone()));
                        c
                    })
                })
                .collect();
        }
        for c in combos {
            let sub = |s: &str| {
                let mut s = s.to_string();
                for (v, x) in &c {
                    s = s.replace(&format!("${{{v}}}"), x);
                }
                s
            };
            let id = sub(id);
            let args: Vec<String> = rest.iter().map(|a| sub(a)).collect();
            for a in std::iter::once(&id).chain(&args) {
                if a.contains("${")
                    || a.chars().any(|ch| ";|&`<>\n".contains(ch))
                    || a.contains("$(")
                {
                    return Err(format!("{id}: refusing {a:?}"));
                }
            }
            let action = match *kind {
                "run" => Action::Run {
                    argv: args,
                    timeout_s: *timeout_s,
                },
                "read" => Action::Read {
                    path: args[0].clone(),
                },
                _ => Action::Follow {
                    path: args[0].clone(),
                },
            };
            out.push(Item {
                id,
                optional: *optional,
                every_s: *every_s,
                action,
                vars: c,
            });
        }
    }
    Ok(out)
}

/// The `part`th `/`-separated part of each path matching `glob`, sorted.
/// Only the last component may hold wildcards (`*`, `?`, `[0-9]`).
fn matches(glob: &str, part: usize) -> Vec<String> {
    // Walk the pattern a segment at a time, so a wildcard may sit in any
    // of them: /sys/class/net/*/bridge is every interface that is a bridge.
    let mut paths: Vec<String> = vec![String::new()];
    for seg in glob.split('/').filter(|s| !s.is_empty()) {
        let wildcard = seg.bytes().any(|b| b"*?[".contains(&b));
        let mut next = Vec::new();
        for base in &paths {
            if !wildcard {
                next.push(format!("{base}/{seg}"));
                continue;
            }
            let dir = if base.is_empty() { "/" } else { base.as_str() };
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| wild(seg.as_bytes(), n.as_bytes()))
                .collect();
            names.sort();
            next.extend(names.into_iter().map(|n| format!("{base}/{n}")));
        }
        paths = next;
    }
    let mut out: Vec<String> = paths
        .into_iter()
        .filter(|p| Path::new(p).exists())
        .filter_map(|p| p.split('/').nth(part).map(str::to_string))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Shell-style match of one name: `*`, `?` and `[a-z0-9]` classes.
fn wild(p: &[u8], s: &[u8]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(b'*') => (0..=s.len()).any(|i| wild(&p[1..], &s[i..])),
        Some(b'?') => !s.is_empty() && wild(&p[1..], &s[1..]),
        Some(b'[') => {
            let Some(end) = p.iter().position(|&b| b == b']') else {
                return false;
            };
            let Some(&c) = s.first() else {
                return false;
            };
            let set = &p[1..end];
            let mut i = 0;
            let mut hit = false;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == b'-' {
                    hit |= (set[i]..=set[i + 2]).contains(&c);
                    i += 3;
                } else {
                    hit |= set[i] == c;
                    i += 1;
                }
            }
            hit && wild(&p[end + 1..], &s[1..])
        }
        Some(&c) => s.first() == Some(&c) && wild(&p[1..], &s[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recipe_expands_each_value() {
        let r = Recipe::parse(
            "cpecontainers-recipe 1\nname t\neach R list wl0 wl1\nrun chanim.${R} 15 5 wl -i ${R} chanim_stats\nfollow syslog 15 /var/log/messages\n",
        )
        .unwrap();
        let items = r.expand().unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].id, "chanim.wl0");
        assert_eq!(items[0].template(), "chanim");
        assert_eq!(items[0].vars, [("R".to_string(), "wl0".to_string())]);
        assert_eq!(
            items[1].action,
            Action::Run {
                argv: ["wl", "-i", "wl1", "chanim_stats"]
                    .map(String::from)
                    .to_vec(),
                timeout_s: 5
            }
        );
        assert_eq!(
            items[2].action,
            Action::Follow {
                path: "/var/log/messages".into()
            }
        );
    }

    #[test]
    fn merged_packs_keep_their_own_variables() {
        // Two chipsets' packs both call their radios RADIO. On a gateway
        // with one chipset the other's has no values, which must leave
        // the first pack's lines as they were.
        let mut r = Recipe::parse(
            "cpecontainers-recipe 1\nname a\neach RADIO list wl0 wl1\nrun chanim.${RADIO} 15 5 wl -i ${RADIO} chanim_stats\n",
        )
        .unwrap();
        r.merge(
            Recipe::parse(
                "cpecontainers-recipe 1\nname b\neach RADIO match /nonexistent/phy[0-9]-ap0 3\nrun air.${RADIO} 15 5 iw dev ${RADIO} survey dump\nfollow hostapd 15 /var/log/messages\n",
            )
            .unwrap(),
        );
        assert_eq!(r.name, "a+b");
        let ids: Vec<String> = r.expand().unwrap().into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["chanim.wl0", "chanim.wl1", "hostapd"]);
    }

    #[test]
    fn each_match_lists_the_filesystem() {
        let d = std::env::temp_dir().join(format!("reflex-recipe-{}", std::process::id()));
        for n in ["wl0", "wl0.1", "wl1", "eth0"] {
            std::fs::create_dir_all(d.join(n)).unwrap();
        }
        let base = d.to_str().unwrap();
        let part = base.split('/').count();
        let r = Recipe::parse(&format!(
            "cpecontainers-recipe 1\nname t\neach R match {base}/wl[0-9] {part}\neach B match {base}/wl* {part}\nrun a.${{R}} 15 5 x ${{R}}\nrun b.${{B}} 15 5 x ${{B}}\n"
        ))
        .unwrap();
        let ids: Vec<String> = r.expand().unwrap().into_iter().map(|i| i.id).collect();
        std::fs::remove_dir_all(&d).ok();
        assert_eq!(ids, ["a.wl0", "a.wl1", "b.wl0", "b.wl0.1", "b.wl1"]);
    }

    #[test]
    fn a_value_or_line_a_shell_would_read_is_refused() {
        let r = Recipe::parse(
            "cpecontainers-recipe 1\nname t\neach R list wl0;id\nrun a.${R} 15 5 x ${R}\n",
        )
        .unwrap();
        assert!(r.expand().unwrap_err().contains("refusing"));
        let r = Recipe::parse("cpecontainers-recipe 1\nname t\nrun a 15 5 sh -c a|b\n").unwrap();
        assert!(r.expand().unwrap_err().contains("refusing"));
    }

    #[test]
    fn a_bad_recipe_says_which_line() {
        for (text, says) in [
            ("name x", "starts with"),
            ("cpecontainers-recipe 1\nrun a 0 5 x", "line 2"),
            (
                "cpecontainers-recipe 1\nname x\nfetch a",
                "not a recipe line",
            ),
            ("cpecontainers-recipe 1\nrun a 15 5 x", "needs a name"),
        ] {
            let e = Recipe::parse(text).unwrap_err();
            assert!(e.contains(says), "{text:?}: {e}");
        }
    }

    #[test]
    fn globs() {
        assert!(wild(b"wl[0-9]", b"wl0"));
        assert!(!wild(b"wl[0-9]", b"wl0.1"));
        assert!(wild(b"wl*", b"wl0.1"));
        assert!(!wild(b"wl*", b"eth0"));
    }
}

#[cfg(test)]
mod optional_and_glob_tests {
    use super::*;

    #[test]
    fn an_optional_line_makes_an_optional_item_and_only_items_take_it() {
        let r = Recipe::parse(
            "cpecontainers-recipe 1\nname t\nread a 60 /proc/uptime\noptional read b 60 /nonexistent\noptional run c 60 5 true\n",
        )
        .unwrap();
        let items = r.expand().unwrap();
        assert_eq!(
            items
                .iter()
                .map(|i| (i.id.as_str(), i.optional))
                .collect::<Vec<_>>(),
            [("a", false), ("b", true), ("c", true)]
        );
        assert!(
            Recipe::parse("cpecontainers-recipe 1\nname t\noptional each R list wl0\n").is_err()
        );
    }

    #[test]
    fn a_wildcard_may_sit_in_any_segment() {
        let base = std::env::temp_dir().join(format!("reflex-glob-{}", std::process::id()));
        for d in ["br0/bridge", "eth0/brport", "eth1/brport", "lo"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let b = base.to_str().unwrap();
        let part = b.split('/').count();
        assert_eq!(matches(&format!("{b}/*/bridge"), part), ["br0"]);
        assert_eq!(matches(&format!("{b}/*/brport"), part), ["eth0", "eth1"]);
        assert_eq!(matches(&format!("{b}/eth[0-9]"), part), ["eth0", "eth1"]);
        std::fs::remove_dir_all(&base).ok();
    }
}
