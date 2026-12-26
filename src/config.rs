//! Agent configuration: the writable parameters of the data model
//! (docs/reflex-1-0-0.xml), relative to `Device.X_ISPX-CO_Reflex.`, as
//! JSON. The same names are what a Controller sets over USP and what the
//! Bulk Data reports carry, so nothing maps between them.

use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
pub struct Config {
    #[serde(default = "yes")]
    pub enable: bool,
    #[serde(default = "default_window")]
    pub window_seconds: u64,
    #[serde(default = "default_history")]
    pub history_windows: usize,
    #[serde(default)]
    pub resolver: String,
    #[serde(default)]
    pub target: Vec<Target>,
    #[serde(default)]
    pub collector: Collector,
    /// Not in the data model and not settable by a Controller: see
    /// `bootstrap`.
    #[serde(default, skip_serializing_if = "Bootstrap::is_empty")]
    pub bootstrap: Bootstrap,
}

/// Settings only the configuration file can give.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
pub struct Bootstrap {
    /// A command, as an argument vector, that prints the collector's URL.
    /// When set it decides the collector: a URL it prints is pushed to,
    /// and none printed means no push, whatever `Collector` says.
    #[serde(default, rename = "CollectorURLCommand")]
    pub collector_url_command: Vec<String>,
    /// The gateway's serial number, reported as `Identity.SerialNumber`.
    /// An agent cannot read it on most gateways, so whatever installs the
    /// agent writes it here (Herder's per-device file: `${device.serial}`).
    #[serde(default)]
    pub serial_number: String,
    /// Packs (docs/packs.md) to collect with, comma separated, in place of
    /// the build's defaults: each a directory, or the name of a pack
    /// compiled into the build. Only the configuration file can name
    /// one: a pack runs programs.
    #[serde(default)]
    pub pack: String,
    /// The operator's own CA, as PEM certificates, trusted for the
    /// collector alone and in place of the public roots there: a
    /// collector reached by a private address has no certificate a
    /// public CA would issue, and a public CA must not be able to stand
    /// in for it. Needs a build with TLS and an `https://` collector.
    #[serde(default, rename = "CollectorCA")]
    pub collector_ca: String,
    /// Which of the installer's settings this file has taken
    /// (src/install.rs). The agent's own note, not a setting.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub installed: String,
    /// A command, as an argument vector, told where the agent talks to
    /// (src/firewall.rs) so a gateway's firewall is opened for those
    /// destinations and no others. Supplied by the gateway's package.
    #[serde(default)]
    pub firewall_command: Vec<String>,
}

impl Bootstrap {
    fn is_empty(&self) -> bool {
        *self == Bootstrap::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
pub struct Target {
    #[serde(default = "yes")]
    pub enable: bool,
    pub alias: String,
    #[serde(rename = "Type")]
    pub kind: Kind,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub protocol_version: AddrFamily,
    #[serde(default = "default_interval")]
    pub interval: u64,
    /// Milliseconds.
    #[serde(default = "default_timeout")]
    pub timeout: u64,
    #[serde(rename = "DSCP", default)]
    pub dscp: u8,
    #[serde(default = "default_block")]
    pub data_block_size: usize,
    #[serde(default)]
    pub query_name: String,
    #[serde(default)]
    pub record_type: Record,
    #[serde(rename = "URL", default)]
    pub url: String,
    /// Microseconds of p95 RTT; 0 disables.
    #[serde(default)]
    pub latency_threshold: u32,
    /// Percent loss; 0 disables.
    #[serde(default)]
    pub loss_threshold: u32,
    #[serde(default)]
    pub auto_path_trace: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Kind {
    #[serde(rename = "ICMP")]
    Icmp,
    #[serde(rename = "TCP")]
    Tcp,
    #[serde(rename = "UDP")]
    Udp,
    #[serde(rename = "DNS")]
    Dns,
    #[serde(rename = "HTTP")]
    Http,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Icmp => "ICMP",
            Kind::Tcp => "TCP",
            Kind::Udp => "UDP",
            Kind::Dns => "DNS",
            Kind::Http => "HTTP",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum AddrFamily {
    #[default]
    Any,
    #[serde(rename = "IPv4")]
    Ipv4,
    #[serde(rename = "IPv6")]
    Ipv6,
}

impl AddrFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            AddrFamily::Any => "Any",
            AddrFamily::Ipv4 => "IPv4",
            AddrFamily::Ipv6 => "IPv6",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Record {
    #[default]
    A,
    #[serde(rename = "AAAA")]
    Aaaa,
}

impl Record {
    pub fn as_str(self) -> &'static str {
        match self {
            Record::A => "A",
            Record::Aaaa => "AAAA",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
pub struct Collector {
    #[serde(default)]
    pub enable: bool,
    #[serde(rename = "URL", default)]
    pub url: String,
    #[serde(default)]
    pub token: String,
}

fn yes() -> bool {
    true
}
fn default_interval() -> u64 {
    5
}
fn default_window() -> u64 {
    300
}
fn default_timeout() -> u64 {
    2000
}
fn default_history() -> usize {
    288
}
fn default_block() -> usize {
    32
}

impl Config {
    pub fn load(path: &str) -> Result<Config, String> {
        let raw = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        Config::parse(&raw)
    }

    pub fn parse(raw: &str) -> Result<Config, String> {
        let c: Config = serde_json::from_str(raw).map_err(|e| format!("config: {e}"))?;
        c.validate()?;
        Ok(c)
    }

    /// A configuration from its JSON form, as a USP Set edits it.
    pub fn from_value(v: serde_json::Value) -> Result<Config, String> {
        let c: Config = serde_json::from_value(v).map_err(|e| e.to_string())?;
        c.validate()?;
        Ok(c)
    }

    /// This configuration with a collector's settings laid over it.
    /// Only what measuring needs can come that way; where to report and
    /// how the collector is found stay the gateway's own.
    pub fn with_settings(&self, settings: &serde_json::Value) -> Result<Config, String> {
        const SETTABLE: [&str; 5] = [
            "Enable",
            "WindowSeconds",
            "HistoryWindows",
            "Resolver",
            "Target",
        ];
        let Some(new) = settings.as_object() else {
            return Err("settings must be an object".into());
        };
        let mut v = serde_json::to_value(self).map_err(|e| e.to_string())?;
        for (k, val) in new {
            if !SETTABLE.contains(&k.as_str()) {
                return Err(format!("settings: {k} cannot be set by a collector"));
            }
            v[k.as_str()] = val.clone();
        }
        Config::from_value(v)
    }

    /// Writes the configuration where it was loaded from, through a
    /// temporary file so a power cut leaves the old one or the new one. A
    /// file mounted into a container by itself cannot be replaced, only
    /// written, so there it is.
    pub fn save(&self, path: &str) -> std::io::Result<()> {
        let tmp = format!("{path}.new");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        match fs::rename(&tmp, path) {
            Err(e) if e.raw_os_error() == Some(libc::EBUSY) => {
                fs::copy(&tmp, path)?;
                fs::remove_file(&tmp)
            }
            r => r,
        }
    }

    /// The ranges and requirements the data model states.
    fn validate(&self) -> Result<(), String> {
        if !(60..=3600).contains(&self.window_seconds) {
            return Err("WindowSeconds must be 60 to 3600".into());
        }
        if !(1..=crate::history::MAX_WINDOWS).contains(&self.history_windows) {
            return Err(format!(
                "HistoryWindows must be 1 to {}",
                crate::history::MAX_WINDOWS
            ));
        }
        let literal = self.resolver.parse::<std::net::IpAddr>().is_ok()
            || (self.resolver.contains('%')
                && crate::addr::resolve(&self.resolver, 53, AddrFamily::Ipv6).is_some());
        if !self.resolver.is_empty() && !literal {
            return Err("Resolver must be an IP address".into());
        }
        if self.target.len() > 32 {
            return Err("at most 32 Target rows".into());
        }
        let mut aliases = std::collections::HashSet::new();
        for t in &self.target {
            let at = |m: &str| format!("Target {}: {m}", t.alias);
            if t.alias.is_empty() || !aliases.insert(t.alias.as_str()) {
                return Err(format!("Target Alias {:?} is empty or repeated", t.alias));
            }
            if !(1..=3600).contains(&t.interval) {
                return Err(at("Interval must be 1 to 3600"));
            }
            if !(100..=30000).contains(&t.timeout) {
                return Err(at("Timeout must be 100 to 30000"));
            }
            if t.dscp > 63 {
                return Err(at("DSCP must be 0 to 63"));
            }
            if t.data_block_size > 1400 {
                return Err(at("DataBlockSize must be at most 1400"));
            }
            if t.loss_threshold > 100 {
                return Err(at("LossThreshold must be 0 to 100"));
            }
            match t.kind {
                Kind::Icmp if t.host.is_empty() => return Err(at("ICMP needs Host")),
                Kind::Tcp if t.host.is_empty() || t.port == 0 => {
                    return Err(at("TCP needs Host and Port"))
                }
                Kind::Dns if t.query_name.is_empty() => return Err(at("DNS needs QueryName")),
                Kind::Udp if t.host.is_empty() => return Err(at("UDP needs Host")),
                Kind::Http => {
                    crate::web::parse_url(&t.url).map_err(|e| at(&format!("URL: {e}")))?;
                }
                _ => {}
            }
        }
        if self.collector.enable {
            crate::web::parse_url(&self.collector.url)
                .map_err(|e| format!("Collector URL: {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(targets: &str) -> Result<Config, String> {
        Config::parse(&format!(r#"{{"Target":[{targets}]}}"#))
    }

    #[test]
    fn parses_model_names_and_defaults() {
        let c = with(r#"{"Alias":"a","Type":"ICMP","Host":"192.0.2.1"}"#).unwrap();
        assert!(c.enable);
        assert_eq!((c.window_seconds, c.history_windows), (300, 288));
        let t = &c.target[0];
        assert_eq!((t.interval, t.timeout, t.data_block_size), (5, 2000, 32));
        assert_eq!(t.protocol_version, AddrFamily::Any);
        assert!(!c.collector.enable);
    }

    #[test]
    fn parses_families_records_and_collector() {
        let c = Config::parse(
            r#"{"Resolver":"2001:db8::53",
                "Target":[{"Alias":"d","Type":"DNS","QueryName":"x.y","RecordType":"AAAA","ProtocolVersion":"IPv6","DSCP":46}],
                "Collector":{"Enable":true,"URL":"http://[2001:db8::10]/r"}}"#,
        )
        .unwrap();
        let t = &c.target[0];
        assert_eq!(
            (t.protocol_version, t.record_type, t.dscp),
            (AddrFamily::Ipv6, Record::Aaaa, 46)
        );
        assert!(c.collector.enable);
    }

    #[test]
    fn enforces_model_ranges() {
        assert!(
            with(r#"{"Alias":"a","Type":"TCP","Host":"h"}"#).is_err(),
            "TCP needs a port"
        );
        assert!(with(r#"{"Alias":"a","Type":"DNS"}"#).is_err());
        assert!(with(r#"{"Alias":"a","Type":"ICMP","Host":"h","Interval":0}"#).is_err());
        assert!(with(r#"{"Alias":"a","Type":"ICMP","Host":"h","DSCP":64}"#).is_err());
        assert!(with(
            r#"{"Alias":"a","Type":"ICMP","Host":"h"},{"Alias":"a","Type":"ICMP","Host":"h"}"#
        )
        .is_err());
        assert!(Config::parse(r#"{"WindowSeconds":30}"#).is_err());
        assert!(Config::parse(r#"{"Collector":{"Enable":true}}"#).is_err());
        assert!(Config::parse(r#"{"Resolver":"dns.example"}"#).is_err());
    }

    #[test]
    fn udp_needs_only_a_host() {
        let ok =
            Config::parse(r#"{"Target":[{"Alias":"r","Type":"UDP","Host":"192.0.2.1"}]}"#).unwrap();
        assert_eq!(ok.target[0].port, 0, "0 is the STAMP port at probe time");
        assert!(Config::parse(r#"{"Target":[{"Alias":"r","Type":"UDP"}]}"#).is_err());
    }

    #[test]
    fn settings_replace_what_measures_and_nothing_else() {
        let base = Config::parse(
            r#"{"Target":[{"Alias":"a","Type":"ICMP","Host":"192.0.2.1"}],
                "Collector":{"Enable":true,"URL":"http://c.example/r"}}"#,
        )
        .unwrap();
        let s = serde_json::json!({
            "WindowSeconds": 120,
            "Target": [{"Alias": "b", "Type": "TCP", "Host": "192.0.2.2", "Port": 80}]
        });
        let c = base.with_settings(&s).unwrap();
        assert_eq!(c.window_seconds, 120);
        assert_eq!(c.target.len(), 1);
        assert_eq!(c.target[0].alias, "b");
        assert_eq!(c.collector, base.collector, "the collector stays local");
        assert_eq!(base.with_settings(&serde_json::json!({})).unwrap(), base);

        let moved = serde_json::json!({"Collector": {"Enable": true, "URL": "http://x/"}});
        assert!(base.with_settings(&moved).is_err());
        let bad = serde_json::json!({"WindowSeconds": 5});
        assert!(base.with_settings(&bad).is_err(), "validated like the file");
        assert!(base.with_settings(&serde_json::json!([])).is_err());
    }

    #[test]
    fn rejects_unknown_names() {
        assert!(Config::parse(r#"{"Windowseconds":300}"#).is_err());
    }
}
