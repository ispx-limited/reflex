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
    },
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
    /// for both, with the larger limit.
    pub fn merge(&mut self, other: Recipe) {
        self.name = format!("{}+{}", self.name, other.name);
        self.limit = self.limit.max(other.limit);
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
                    })
                }
                [kind @ ("read" | "follow"), id, every, path] => r.lines.push(Line::Item {
                    id: (*id).to_string(),
                    every_s: secs(every, n, "every")?,
                    kind: if *kind == "read" { "read" } else { "follow" },
                    rest: vec![(*path).to_string()],
                    timeout_s: 0,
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

    /// The concrete items, each variable's values found now (an `each
    /// match` lists the filesystem).
    pub fn expand(&self) -> Result<Vec<Item>, String> {
        let mut vars: Vec<(String, Vec<String>)> = Vec::new();
        for l in &self.lines {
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
        for l in &self.lines {
            let Line::Item {
                id,
                every_s,
                kind,
                rest,
                timeout_s,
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
                    every_s: *every_s,
                    action,
                    vars: c,
                });
            }
        }
        Ok(out)
    }
}

/// The `part`th `/`-separated part of each path matching `glob`, sorted.
/// Only the last component may hold wildcards (`*`, `?`, `[0-9]`).
fn matches(glob: &str, part: usize) -> Vec<String> {
    let (dir, pat) = glob.rsplit_once('/').unwrap_or((".", glob));
    let mut out: Vec<String> = std::fs::read_dir(if dir.is_empty() { "/" } else { dir })
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| wild(pat.as_bytes(), n.as_bytes()))
        .filter_map(|n| {
            let full = format!("{dir}/{n}");
            Path::new(&full)
                .exists()
                .then(|| full.split('/').nth(part).map(str::to_string))?
        })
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
