//! `Device.X_ISPX-CO_Reflex.` as a USP Service serves it.
//!
//! Reads come from `Agent::live` rendered to full paths; writes edit the
//! configuration's JSON form, whose keys are the model's parameter names,
//! and go through `Config::from_value`, so a USP Set and a config file are
//! validated by the same code.

use super::schema::OBJECTS;
use crate::agent::Agent;
use crate::config::Config;
use crate::report::{datetime, ROOT};
use serde_json::Value;

pub struct Object {
    pub path: &'static str,
    pub multi: bool,
    pub writable: bool,
    pub unique_keys: &'static [&'static str],
    pub params: &'static [Param],
    pub commands: &'static [Command],
    pub events: &'static [Event],
}

pub struct Param {
    pub name: &'static str,
    /// USP ParamValueType.
    pub ty: u8,
    pub writable: bool,
}

/// An instance path and its unique keys.
pub type Instance = (String, Vec<(String, String)>);

pub struct Command {
    pub name: &'static str,
    pub is_async: bool,
    pub inputs: &'static [&'static str],
    pub outputs: &'static [&'static str],
}

pub struct Event {
    pub name: &'static str,
    pub args: &'static [&'static str],
}

/// USP error codes (TR-369 section on error codes).
pub const ERR_INTERNAL: u32 = 7003;
pub const ERR_INVALID_ARGUMENTS: u32 = 7004;
pub const ERR_UNSUPPORTED_PARAM: u32 = 7010;
pub const ERR_INVALID_VALUE: u32 = 7012;
pub const ERR_NOT_WRITABLE: u32 = 7013;
pub const ERR_NOT_CREATABLE: u32 = 7018;
pub const ERR_COMMAND_FAILURE: u32 = 7022;
pub const ERR_INVALID_PATH: u32 = 7026;

/// Commands this build carries, all of the model's; one added to the
/// model is left out of GetSupportedDM until it is built.
pub const BUILT_COMMANDS: &[&str] = &["ProbeNow()", "HTTPTest()", "PathTrace()"];

/// The schema form of an instance path: instance numbers become `{i}`.
pub fn schema_path(path: &str) -> String {
    path.split('.')
        .map(|s| {
            if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                "{i}"
            } else {
                s
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

pub fn find_object(schema: &str) -> Option<&'static Object> {
    OBJECTS.iter().find(|o| o.path == schema)
}

fn find_param(full: &str) -> Option<&'static Param> {
    let schema = schema_path(full);
    let (obj, name) = schema.rsplit_once('.')?;
    find_object(&format!("{obj}."))?
        .params
        .iter()
        .find(|p| p.name == name)
}

fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Every parameter's current value, by full instance path, in model order.
pub fn values(agent: &Agent) -> Vec<(String, String)> {
    let live = agent.live();
    let mut out: Vec<(String, String)> = live
        .params()
        .into_iter()
        .map(|(k, v)| (format!("{ROOT}{k}"), text(&v)))
        .collect();
    out.push((format!("{ROOT}Collector.Token"), String::new()));
    for (i, t) in live.config.target.iter().enumerate() {
        let base = format!("{ROOT}Target.{}.History.", i + 1);
        let mut cols: [(&str, Vec<String>); 8] = [
            ("WindowEnd", vec![]),
            ("Sent", vec![]),
            ("Lost", vec![]),
            ("Errors", vec![]),
            ("AverageRTT", vec![]),
            ("P95RTT", vec![]),
            ("MaximumRTT", vec![]),
            ("Jitter", vec![]),
        ];
        for w in agent.history.iter() {
            let Some(k) = w.config.target.iter().position(|x| x.alias == t.alias) else {
                continue;
            };
            let s = &w.targets[k].1;
            let row = [
                datetime(w.end),
                s.sent.to_string(),
                s.lost.to_string(),
                s.errors.to_string(),
                s.avg.unwrap_or(0).to_string(),
                s.p95.unwrap_or(0).to_string(),
                s.max.unwrap_or(0).to_string(),
                s.jitter.unwrap_or(0).to_string(),
            ];
            for (c, v) in cols.iter_mut().zip(row) {
                c.1.push(v);
            }
        }
        for (name, col) in cols {
            out.push((format!("{base}{name}"), col.join(",")));
        }
    }
    out
}

/// Whether instance path `path` matches a requested path, where `*`
/// stands for any one instance number and a trailing `.` takes the
/// whole subtree.
pub fn matches(requested: &str, path: &str) -> bool {
    let (req, whole) = match requested.strip_suffix('.') {
        Some(r) => (r, true),
        None => (requested, false),
    };
    let mut want = req.split('.');
    let mut have = path.trim_end_matches('.').split('.');
    loop {
        match (want.next(), have.next()) {
            (None, None) => return true,
            (None, Some(_)) => return whole,
            (Some(_), None) => return false,
            (Some(w), Some(h)) => {
                let any = w == "*" && h.bytes().all(|b| b.is_ascii_digit());
                if w != h && !any {
                    return false;
                }
            }
        }
    }
}

/// One Get requested path: `Ok` holds (object path, parameter name,
/// value) for every match, or the path is invalid.
pub fn get(
    values: &[(String, String)],
    requested: &str,
) -> Result<Vec<(String, String, String)>, u32> {
    if requested.contains('[') {
        // Search expressions are not supported by this Service.
        return Err(ERR_INVALID_PATH);
    }
    let found: Vec<(String, String, String)> = values
        .iter()
        .filter(|(p, _)| matches(requested, p))
        .map(|(p, v)| {
            let (obj, name) = p.rsplit_once('.').unwrap();
            (format!("{obj}."), name.to_string(), v.clone())
        })
        .collect();
    // A path to a table with no rows is valid and has no results.
    let known_table = requested.ends_with('.') && {
        let s = schema_path(requested);
        OBJECTS
            .iter()
            .any(|o| o.path.starts_with(&s) || s.starts_with(o.path))
    };
    if found.is_empty() && !known_table {
        return Err(ERR_INVALID_PATH);
    }
    Ok(found)
}

/// Instances of the multi-instance objects under `requested`, with their
/// unique keys.
pub fn instances(agent: &Agent, requested: &str) -> Result<Vec<Instance>, u32> {
    let s = schema_path(requested);
    if !OBJECTS
        .iter()
        .any(|o| o.path.starts_with(&s) || s.starts_with(o.path))
    {
        return Err(ERR_INVALID_PATH);
    }
    let mut found: Vec<Instance> = agent
        .config
        .target
        .iter()
        .enumerate()
        .map(|(i, t)| {
            (
                format!("{ROOT}Target.{}.", i + 1),
                vec![("Alias".to_string(), t.alias.clone())],
            )
        })
        .collect();
    found.retain(|(p, _)| matches(requested, p));
    Ok(found)
}

/// The model's objects under `requested`, for GetSupportedDM, parents
/// first.
pub fn supported(requested: &str) -> Option<Vec<&'static Object>> {
    let s = schema_path(requested);
    let objs: Vec<&'static Object> = OBJECTS.iter().filter(|o| o.path.starts_with(&s)).collect();
    (!objs.is_empty()).then_some(objs)
}

/// The JSON slot for a parameter of the configuration, from its path
/// relative to `ROOT`: `WindowSeconds`, `Target.2.Host`, `Collector.URL`.
fn slot<'a>(cfg: &'a mut Value, rel: &str) -> Option<&'a mut Value> {
    let parts: Vec<&str> = rel.split('.').collect();
    match parts.as_slice() {
        [name] => cfg.get_mut(*name),
        ["Collector", name] => cfg
            .get_mut("Collector")?
            .as_object_mut()?
            .entry(*name)
            .or_insert(Value::Null)
            .into(),
        ["Target", i, name] => {
            let k = i.parse::<usize>().ok()?.checked_sub(1)?;
            let row = cfg.get_mut("Target")?.get_mut(k)?.as_object_mut()?;
            Some(row.entry(*name).or_insert(Value::Null))
        }
        _ => None,
    }
}

/// A value from its USP string form, typed by the parameter.
fn typed(p: &Param, v: &str) -> Result<Value, String> {
    match p.ty {
        2 => match v {
            "true" | "1" => Ok(Value::Bool(true)),
            "false" | "0" => Ok(Value::Bool(false)),
            _ => Err(format!("{} must be a boolean", p.name)),
        },
        6 | 7 | 9 | 10 => v
            .parse::<i64>()
            .map(Value::from)
            .map_err(|_| format!("{} must be a number", p.name)),
        _ => Ok(Value::String(v.to_string())),
    }
}

#[derive(Debug)]
pub struct SetError {
    pub code: u32,
    pub msg: String,
    /// The parameter at fault, when one is.
    pub param: Option<String>,
}

fn set_err(code: u32, msg: impl Into<String>, param: Option<&str>) -> SetError {
    SetError {
        code,
        msg: msg.into(),
        param: param.map(str::to_string),
    }
}

/// The configuration's JSON form with `settings` applied: each is a full
/// parameter path and its new value.
pub fn set(cfg: &Config, settings: &[(String, String)]) -> Result<Config, SetError> {
    let mut v =
        serde_json::to_value(cfg).map_err(|e| set_err(ERR_INTERNAL, e.to_string(), None))?;
    for (path, value) in settings {
        let p = find_param(path)
            .ok_or_else(|| set_err(ERR_UNSUPPORTED_PARAM, "no such parameter", Some(path)))?;
        if !p.writable {
            return Err(set_err(
                ERR_NOT_WRITABLE,
                "parameter is read-only",
                Some(path),
            ));
        }
        let rel = path.strip_prefix(ROOT).unwrap_or(path);
        let t = typed(p, value).map_err(|e| set_err(ERR_INVALID_VALUE, e, Some(path)))?;
        let s = slot(&mut v, rel)
            .ok_or_else(|| set_err(ERR_INVALID_PATH, "no such instance", Some(path)))?;
        *s = t;
    }
    Config::from_value(v).map_err(|e| set_err(ERR_INVALID_VALUE, e, None))
}

/// The configuration with a new Target row from `settings` (parameter
/// names relative to the row), and the row's instance number.
pub fn add_target(
    cfg: &Config,
    settings: &[(String, String)],
) -> Result<(Config, usize), SetError> {
    let obj = find_object(&format!("{ROOT}Target.{{i}}.")).unwrap();
    let mut row = serde_json::Map::new();
    for (name, value) in settings {
        let p = obj
            .params
            .iter()
            .find(|p| p.name == name.as_str())
            .ok_or_else(|| set_err(ERR_UNSUPPORTED_PARAM, "no such parameter", Some(name)))?;
        if !p.writable {
            return Err(set_err(
                ERR_NOT_WRITABLE,
                "parameter is read-only",
                Some(name),
            ));
        }
        row.insert(
            name.clone(),
            typed(p, value).map_err(|e| set_err(ERR_INVALID_VALUE, e, Some(name)))?,
        );
    }
    let n = cfg.target.len() + 1;
    // An Alias the Controller did not give is assigned, as TR-181 Alias
    // parameters are.
    row.entry("Alias").or_insert_with(|| {
        let mut k = n;
        while cfg.target.iter().any(|t| t.alias == format!("cpe-{k}")) {
            k += 1;
        }
        Value::String(format!("cpe-{k}"))
    });
    let mut v =
        serde_json::to_value(cfg).map_err(|e| set_err(ERR_INTERNAL, e.to_string(), None))?;
    v["Target"].as_array_mut().unwrap().push(Value::Object(row));
    Config::from_value(v)
        .map(|c| (c, n))
        .map_err(|e| set_err(ERR_INVALID_VALUE, e, None))
}

/// The configuration without the Target rows at `paths`.
pub fn delete_targets(cfg: &Config, paths: &[usize]) -> Config {
    let mut c = cfg.clone();
    let mut idx: Vec<usize> = paths.iter().filter_map(|i| i.checked_sub(1)).collect();
    idx.sort_unstable();
    idx.dedup();
    for i in idx.into_iter().rev() {
        if i < c.target.len() {
            c.target.remove(i);
        }
    }
    c
}

/// The instance number of `Device.X_ISPX-CO_Reflex.Target.N.`.
pub fn target_index(path: &str) -> Option<usize> {
    path.strip_prefix(ROOT)?
        .strip_prefix("Target.")?
        .trim_end_matches('.')
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::parse(
            r#"{"Enable":false,"Target":[{"Alias":"bng","Type":"ICMP","Host":"192.0.2.1"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn paths_match_wildcards_and_subtrees() {
        let p = "Device.X_ISPX-CO_Reflex.Target.2.Result.P95RTT";
        assert!(matches("Device.X_ISPX-CO_Reflex.", p));
        assert!(matches("Device.X_ISPX-CO_Reflex.Target.*.Result.P95RTT", p));
        assert!(matches("Device.X_ISPX-CO_Reflex.Target.2.", p));
        assert!(!matches("Device.X_ISPX-CO_Reflex.Target.1.", p));
        assert!(!matches("Device.X_ISPX-CO_Reflex.Target.2.Result.P95", p));
        assert!(!matches("Device.X_ISPX-CO_Reflex.Target.*.Result", p));
        assert_eq!(
            schema_path(p),
            "Device.X_ISPX-CO_Reflex.Target.{i}.Result.P95RTT"
        );
    }

    #[test]
    fn get_groups_by_object_and_rejects_unknown_paths() {
        let v = vec![
            (format!("{ROOT}Enable"), "true".to_string()),
            (format!("{ROOT}Target.1.Alias"), "bng".to_string()),
            (format!("{ROOT}Target.1.Result.Sent"), "5".to_string()),
        ];
        let r = get(&v, &format!("{ROOT}Target.1.")).unwrap();
        assert_eq!(
            r,
            vec![
                (format!("{ROOT}Target.1."), "Alias".into(), "bng".into()),
                (format!("{ROOT}Target.1.Result."), "Sent".into(), "5".into()),
            ]
        );
        assert_eq!(get(&v, &format!("{ROOT}Nope")), Err(ERR_INVALID_PATH));
        assert_eq!(get(&v, &format!("{ROOT}Target.9.")).unwrap(), vec![]);
        assert_eq!(
            get(&v, &format!("{ROOT}Target.[Alias==\"bng\"].")),
            Err(ERR_INVALID_PATH)
        );
    }

    #[test]
    fn set_validates_through_the_config() {
        let c = cfg();
        let s = |p: &str, v: &str| vec![(format!("{ROOT}{p}"), v.to_string())];
        let n = set(&c, &s("Target.1.Host", "2001:db8::1")).unwrap();
        assert_eq!(n.target[0].host, "2001:db8::1");
        assert_eq!(
            set(&c, &s("WindowSeconds", "600")).unwrap().window_seconds,
            600
        );
        assert_eq!(
            set(&c, &s("Collector.Token", "t")).unwrap().collector.token,
            "t"
        );
        assert_eq!(
            set(&c, &s("WindowSeconds", "5")).err().unwrap().code,
            ERR_INVALID_VALUE
        );
        assert_eq!(
            set(&c, &s("Status", "x")).err().unwrap().code,
            ERR_NOT_WRITABLE
        );
        assert_eq!(
            set(&c, &s("Target.1.Type", "SMTP")).err().unwrap().code,
            ERR_INVALID_VALUE
        );
        assert_eq!(
            set(&c, &s("Target.4.Host", "x")).err().unwrap().code,
            ERR_INVALID_PATH
        );
        assert_eq!(
            set(&c, &s("Enable", "maybe")).err().unwrap().code,
            ERR_INVALID_VALUE
        );
    }

    #[test]
    fn the_bootstrap_command_is_out_of_a_controllers_reach() {
        let c =
            Config::parse(r#"{"Enable":false,"Bootstrap":{"CollectorURLCommand":["/bin/true"]}}"#)
                .unwrap();
        for path in [
            "Bootstrap.CollectorURLCommand",
            "Bootstrap",
            "Bootstrap.CollectorURLCommand.1",
        ] {
            let r = set(&c, &[(format!("{ROOT}{path}"), "/bin/sh".to_string())]);
            assert!(r.is_err(), "{path} must not be settable");
        }
        // A Set elsewhere keeps the file's bootstrap as it was.
        let n = set(&c, &[(format!("{ROOT}WindowSeconds"), "600".to_string())]).unwrap();
        assert_eq!(n.bootstrap, c.bootstrap);
    }

    #[test]
    fn add_assigns_an_alias_and_delete_removes_rows() {
        let c = cfg();
        let (n, i) = add_target(
            &c,
            &[
                ("Type".into(), "TCP".into()),
                ("Host".into(), "h".into()),
                ("Port".into(), "443".into()),
            ],
        )
        .unwrap();
        assert_eq!((i, n.target[1].alias.as_str()), (2, "cpe-2"));
        assert!(
            add_target(&c, &[("Type".into(), "TCP".into())]).is_err(),
            "TCP needs Host and Port"
        );
        assert!(delete_targets(&n, &[1]).target[0].alias == "cpe-2");
        assert_eq!(target_index(&format!("{ROOT}Target.12.")), Some(12));
    }

    #[test]
    fn schema_covers_what_the_agent_reports() {
        // Every parameter the agent renders exists in the XML's schema.
        let closed = crate::report::tests::closed(cfg(), vec![Default::default()]);
        for (k, _) in closed.params() {
            assert!(
                find_param(&format!("{ROOT}{k}")).is_some(),
                "{k} is not in the data model"
            );
        }
        for c in BUILT_COMMANDS {
            assert!(OBJECTS[0].commands.iter().any(|x| x.name == *c));
        }
    }
}
