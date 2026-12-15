//! Packs: what to collect from a gateway and how to read it, as text
//! (docs/packs.md). `template` turns output into records.

pub mod embedded;
pub mod outputs;
pub mod recipe;
pub mod run;
pub mod runner;
pub mod template;

use std::io::Read;

/// `reflex pack ...`, the tools for writing a pack. Returns the exit code.
pub fn cli(args: Vec<String>) -> i32 {
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["try", path] => try_template(path),
        ["test", dir] => test(dir),
        ["run", dir] => run_once(dir),
        _ => {
            eprintln!(
                "usage: reflex pack try TEMPLATE < OUTPUT   the records a template makes of some output\n       reflex pack test DIR                 every sample against its expected records\n       reflex pack run DIR                  collect once on this machine and print the values"
            );
            2
        }
    }
}

fn try_template(path: &str) -> i32 {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("reflex: {path}: {e}");
            return 1;
        }
    };
    let t = match template::Template::compile(&text) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{path}: {e}");
            return 1;
        }
    };
    let mut input = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut input) {
        eprintln!("reflex: stdin: {e}");
        return 1;
    }
    println!("{}", t.parse(&input).to_json());
    0
}

/// Parses `samples/NAME.txt`, and each variant `samples/NAME-VARIANT.txt`,
/// with `templates/NAME.tpl`, and compares with the `.json` of the same
/// name. A sample without its .json has the records printed, to review
/// and save.
fn test(dir: &str) -> i32 {
    let pack = match runner::Pack::load(dir) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let mut files: Vec<String> = std::fs::read_dir(format!("{dir}/samples"))
        .map(|d| {
            d.filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter_map(|f| f.strip_suffix(".txt").map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut failed = 0;
    for (name, t) in &pack.templates {
        let mine: Vec<&String> = files
            .iter()
            .filter(|f| {
                *f == name
                    || f.strip_prefix(name.as_str())
                        .is_some_and(|r| r.starts_with('-'))
            })
            .collect();
        if mine.is_empty() {
            println!("{name}: no sample");
            continue;
        }
        for sample in mine {
            let Ok(input) = std::fs::read_to_string(format!("{dir}/samples/{sample}.txt")) else {
                continue;
            };
            let got = t.parse(&input).to_json();
            let want = format!("{dir}/samples/{sample}.json");
            match std::fs::read_to_string(&want)
                .ok()
                .and_then(|w| serde_json::from_str::<serde_json::Value>(&w).ok())
            {
                Some(w) if w == got => println!("{sample}: ok"),
                Some(w) => {
                    failed += 1;
                    println!("{sample}: differs from {want}\n  want {w}\n  got  {got}");
                }
                None => println!("{sample}: no {want}; the records are\n{got}"),
            }
        }
    }
    i32::from(failed > 0)
}

/// Collects every item once and prints the values a window would report.
fn run_once(dir: &str) -> i32 {
    let pack = match runner::Pack::load(dir) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let mut r = runner::Runner::new(pack);
    r.tick(0);
    for (k, v) in r.close(0) {
        println!("{k} = {v}");
    }
    0
}

#[cfg(test)]
mod tests {
    // Every pack in the repository parses its samples as recorded.
    #[test]
    fn every_pack_matches_its_samples() {
        for e in std::fs::read_dir("packs").unwrap().flatten() {
            let dir = e.path();
            assert_eq!(super::test(dir.to_str().unwrap()), 0, "{}", dir.display());
        }
    }

    #[test]
    fn the_embedded_pack_compiles() {
        if let Some(p) = super::embedded::pack() {
            p.unwrap();
        }
    }
}
