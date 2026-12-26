//! Settings given at install: environment variables, which is what a
//! gateway's software module management passes to an app (`EnvVariable` of
//! `InstallDU()`).
//!
//! They are the installer's word, as the configuration file is, so they
//! can say anything the file can. They are laid over the file once, when
//! they are new, and saved with a mark of what they were: a Controller's
//! later Set is then kept through a restart, and a reinstall with other
//! variables takes effect.

use crate::config::Config;
use serde_json::{json, Map, Value};

/// The settings the environment gives, in the configuration file's own
/// shape; none when it gives none.
pub fn settings(var: impl Fn(&str) -> Option<String>) -> Result<Option<Value>, String> {
    let var = |n: &str| var(n).filter(|v| !v.trim().is_empty());
    let mut all = match var("REFLEX_SETTINGS") {
        Some(raw) => match serde_json::from_str(&raw) {
            Ok(Value::Object(m)) => m,
            Ok(_) => return Err("REFLEX_SETTINGS must be a JSON object".into()),
            Err(e) => return Err(format!("REFLEX_SETTINGS: {e}")),
        },
        None => Map::new(),
    };
    let mut put = |object: &str, name: &str, v: Value| {
        let o = all.entry(object).or_insert_with(|| json!({}));
        if let Some(o) = o.as_object_mut() {
            o.insert(name.into(), v);
        }
    };
    if let Some(url) = var("REFLEX_COLLECTOR_URL") {
        put("Collector", "URL", json!(url));
        put("Collector", "Enable", json!(true));
    }
    for (name, object, field) in [
        ("REFLEX_COLLECTOR_TOKEN", "Collector", "Token"),
        ("REFLEX_SERIAL_NUMBER", "Bootstrap", "SerialNumber"),
        ("REFLEX_PACK", "Bootstrap", "Pack"),
    ] {
        if let Some(v) = var(name) {
            put(object, field, json!(v));
        }
    }
    Ok((!all.is_empty()).then_some(Value::Object(all)))
}

/// Which settings these are, for telling new ones from the ones already
/// applied. FNV-1a: it only has to differ when they do.
fn mark(settings: &Value) -> String {
    let h = settings
        .to_string()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{h:016x}")
}

/// `config` with the installer's settings laid over it, or none when it
/// has taken these already. `Collector` and `Bootstrap` are merged field
/// by field; anything else given replaces what the file had.
pub fn applied(config: &Config, settings: &Value) -> Result<Option<Config>, String> {
    let mark = mark(settings);
    if config.bootstrap.installed == mark {
        return Ok(None);
    }
    let mut v = serde_json::to_value(config).map_err(|e| e.to_string())?;
    for (k, new) in settings.as_object().into_iter().flatten() {
        match (v.get_mut(k.as_str()), new) {
            (Some(Value::Object(have)), Value::Object(new)) => {
                have.extend(new.iter().map(|(k, v)| (k.clone(), v.clone())))
            }
            _ => v[k.as_str()] = new.clone(),
        }
    }
    let mut c = Config::from_value(v).map_err(|e| format!("install settings: {e}"))?;
    c.bootstrap.installed = mark;
    Ok(Some(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(vars: &[(&str, &str)]) -> Result<Option<Value>, String> {
        settings(|n| {
            vars.iter()
                .find(|(k, _)| *k == n)
                .map(|(_, v)| v.to_string())
        })
    }

    #[test]
    fn no_variables_are_no_settings() {
        assert_eq!(env(&[]), Ok(None));
        assert_eq!(env(&[("REFLEX_COLLECTOR_URL", " ")]), Ok(None));
    }

    #[test]
    fn a_collector_url_turns_reporting_on() {
        let s = env(&[
            ("REFLEX_COLLECTOR_URL", "http://c.example/r"),
            ("REFLEX_COLLECTOR_TOKEN", "t"),
            ("REFLEX_SERIAL_NUMBER", "SN1"),
        ])
        .unwrap()
        .unwrap();
        let file = Config::parse(r#"{"WindowSeconds":120}"#).unwrap();
        let c = applied(&file, &s).unwrap().unwrap();
        assert!(c.collector.enable);
        assert_eq!(c.collector.url, "http://c.example/r");
        assert_eq!(c.collector.token, "t");
        assert_eq!(c.bootstrap.serial_number, "SN1");
        assert_eq!(c.window_seconds, 120, "what is not given stays");
    }

    #[test]
    fn a_later_change_outlives_a_restart_and_a_reinstall_wins() {
        let first = env(&[("REFLEX_COLLECTOR_URL", "http://one.example/")])
            .unwrap()
            .unwrap();
        let mut c = applied(&Config::parse("{}").unwrap(), &first)
            .unwrap()
            .unwrap();
        c.collector.url = "http://set.example/".into();
        let saved = Config::parse(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(applied(&saved, &first), Ok(None));

        let second = env(&[("REFLEX_COLLECTOR_URL", "http://two.example/")])
            .unwrap()
            .unwrap();
        let c = applied(&saved, &second).unwrap().unwrap();
        assert_eq!(c.collector.url, "http://two.example/");
    }

    #[test]
    fn everything_the_file_can_say_can_be_given() {
        let s = env(&[
            (
                "REFLEX_SETTINGS",
                r#"{"Target":[{"Alias":"a","Type":"ICMP","Host":"192.0.2.1"}]}"#,
            ),
            ("REFLEX_PACK", "linux"),
        ])
        .unwrap()
        .unwrap();
        let c = applied(&Config::parse("{}").unwrap(), &s).unwrap().unwrap();
        assert_eq!(c.target.len(), 1);
        assert_eq!(c.bootstrap.pack, "linux");
    }

    #[test]
    fn a_wrong_setting_is_an_error() {
        assert!(env(&[("REFLEX_SETTINGS", "[]")]).is_err());
        assert!(env(&[("REFLEX_SETTINGS", "{")]).is_err());
        let s = env(&[("REFLEX_SETTINGS", r#"{"WindowSecond":60}"#)])
            .unwrap()
            .unwrap();
        assert!(applied(&Config::parse("{}").unwrap(), &s).is_err());
    }
}
