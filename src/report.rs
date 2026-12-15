//! A report is one closed window of the data model in docs/reflex-1-0-0.xml,
//! written in TR-181's HTTP Bulk Data JSON encoding (NameValuePair): each
//! key is a full parameter path under `Device.X_ISPX-CO_Reflex.`. The same
//! names a USP Controller reads with Get are the ones a collector receives,
//! so one parser serves both. Unknown values are left out rather than sent
//! empty, which the Bulk Data encoding allows.

use crate::caps::Vantage;
use crate::config::Config;
use crate::probe::State;
use crate::stats::Summary;
use serde_json::{json, Map, Value};
use std::sync::Arc;

pub const ROOT: &str = "Device.X_ISPX-CO_Reflex.";

/// One closed window, as the history holds it. Configuration and vantage
/// are shared with neighbouring windows until they change, so a window
/// costs little more than its summaries.
#[derive(Debug, Clone)]
pub struct Closed {
    /// Unix seconds at the end of the window.
    pub end: u64,
    pub config: Arc<Config>,
    pub vantage: Arc<Vantage>,
    /// One per `config.target`, in order.
    pub targets: Vec<(State, Summary)>,
    pub collector: CollectorState,
    /// The pack's values at the end of the window, relative to `ROOT`;
    /// `None` without a pack.
    pub pack: Option<Arc<Vec<(String, Value)>>>,
}

/// `Collector.`, as the agent stood when the window closed. The token is
/// never reported.
#[derive(Debug, Clone, Default)]
pub struct CollectorState {
    /// Where the agent reports when that came from the bootstrap command
    /// rather than the configuration, without its userinfo.
    pub bootstrapped: Option<String>,
    pub status: &'static str,
    pub last_delivery: Option<u64>,
    pub pending: u64,
    pub dropped: u64,
}

/// A duration as the data model's unsignedInt microseconds.
pub fn micros(d: std::time::Duration) -> u32 {
    d.as_micros().min(u32::MAX as u128) as u32
}

/// `dateTime` in the form TR-106 requires for an absolute time, UTC.
pub fn datetime(secs: u64) -> String {
    // Days to civil date, from Howard Hinnant's chrono-compatible algorithms.
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem / 60 % 60,
        rem % 60
    )
}

impl Closed {
    /// About what the window holds in memory beyond what it shares, for
    /// the history's byte budget: its target summaries and the pack's
    /// readings, which are most of it in a busy home.
    pub fn approx_bytes(&self) -> usize {
        // What the allocator takes for n bytes: rounded up to 16 plus a
        // header. Without it a busy home's windows were counted at about
        // two thirds of what they cost on a 32-bit gateway, so the budget
        // held half again as much as it says.
        fn heap(n: usize) -> usize {
            if n == 0 {
                0
            } else {
                (n + 16 + 15) & !15
            }
        }
        fn value(v: &Value) -> usize {
            match v {
                Value::String(s) => heap(s.capacity()),
                Value::Array(a) => {
                    heap(a.capacity() * std::mem::size_of::<Value>())
                        + a.iter().map(value).sum::<usize>()
                }
                Value::Object(o) => o
                    .iter()
                    .map(|(k, v)| heap(k.capacity()) + std::mem::size_of::<Value>() + value(v))
                    .sum(),
                _ => 0,
            }
        }
        let pack: usize = self.pack.as_ref().map_or(0, |p| {
            heap(p.capacity() * std::mem::size_of::<(String, Value)>())
                + p.iter()
                    .map(|(k, v)| heap(k.capacity()) + value(v))
                    .sum::<usize>()
        });
        heap(std::mem::size_of::<Closed>())
            + heap(self.targets.len() * std::mem::size_of::<(State, Summary)>())
            + pack
    }

    /// The full Bulk Data JSON document for this one window.
    #[cfg(test)]
    pub fn bulk_data(&self) -> Value {
        json!({ "Report": [self.bulk_data_report()] })
    }

    /// This window as one entry of a Bulk Data JSON `Report` array.
    /// Unknown values are left out, which the encoding allows.
    pub fn bulk_data_report(&self) -> Value {
        let mut r = Map::new();
        r.insert("CollectionTime".into(), json!(self.end));
        for (k, v) in self.params() {
            if !v.is_null() {
                r.insert(format!("{ROOT}{k}"), v);
            }
        }
        Value::Object(r)
    }

    /// The agent saying it has started, as a report entry: what it is
    /// configured to do and what it found, and no results, because no
    /// window has closed.
    pub fn started_report(&self) -> Value {
        let mut r = self.bulk_data_report();
        if let Value::Object(m) = &mut r {
            m.retain(|k, _| !k.contains(".Result."));
        }
        r
    }

    /// Every parameter the window knows, relative to `ROOT`; `null` for a
    /// value the agent does not have.
    pub fn params(&self) -> Vec<(String, Value)> {
        let mut r = Vec::with_capacity(32 + 40 * self.targets.len());
        let mut put = |k: &str, v: Value| r.push((k.to_string(), v));
        let text = |x: &str| json!((!x.is_empty()).then_some(x));
        let cfg = &*self.config;
        put("Enable", json!(cfg.enable));
        put(
            "Status",
            json!(if cfg.enable { "Enabled" } else { "Disabled" }),
        );
        put("Version", json!(env!("CARGO_PKG_VERSION")));
        put("WindowSeconds", json!(cfg.window_seconds));
        put("HistoryWindows", json!(cfg.history_windows));
        put("Resolver", text(&cfg.resolver));
        put("TargetNumberOfEntries", json!(cfg.target.len()));

        let v = &*self.vantage;
        put("Identity.SerialNumber", text(&cfg.bootstrap.serial_number));
        put("Identity.MACAddress", json!(v.mac));
        put("Vantage.IPv4Interface", json!(v.interface));
        put(
            "Vantage.IPv4Address",
            json!(v.address.map(|a| a.to_string())),
        );
        put("Vantage.IPv4AddressScope", json!(v.address_scope));
        put(
            "Vantage.IPv4Gateway",
            json!(v.gateway.map(|a| a.to_string())),
        );
        put("Vantage.IPv6Interface", json!(v.interface_v6));
        put(
            "Vantage.IPv6Address",
            json!(v.address_v6.map(|a| a.to_string())),
        );
        put("Vantage.IPv6AddressScope", json!(v.address_v6_scope));
        put(
            "Vantage.IPv6Gateway",
            json!(v.gateway_v6.map(|a| a.ip().to_string())),
        );
        put(
            "Vantage.Resolver",
            json!(v.resolver.map(|a| a.ip().to_string())),
        );
        put("Vantage.ResolverSource", json!(v.resolver_source));
        put("Vantage.ICMPv4Method", json!(v.icmp));
        put("Vantage.ICMPv6Method", json!(v.icmpv6));
        put("Vantage.PathTraceMethod", json!(v.path_trace));
        put("Vantage.USPBroker", json!(v.usp_broker));

        let end = datetime(self.end);
        for (i, (c, (state, s))) in cfg.target.iter().zip(&self.targets).enumerate() {
            let p = format!("Target.{}.", i + 1);
            for (k, val) in [
                ("Enable", json!(c.enable)),
                ("Alias", json!(c.alias)),
                ("Type", json!(c.kind.as_str())),
                ("Host", text(&c.host)),
                ("Port", json!(c.port)),
                ("ProtocolVersion", json!(c.protocol_version.as_str())),
                ("Interval", json!(c.interval)),
                ("Timeout", json!(c.timeout)),
                ("DSCP", json!(c.dscp)),
                ("DataBlockSize", json!(c.data_block_size)),
                ("QueryName", text(&c.query_name)),
                ("RecordType", json!(c.record_type.as_str())),
                ("URL", text(&c.url)),
                ("LatencyThreshold", json!(c.latency_threshold)),
                ("LossThreshold", json!(c.loss_threshold)),
                ("AutoPathTrace", json!(c.auto_path_trace)),
                ("Status", json!(state.status)),
                ("Method", text(&state.method)),
                (
                    "ResolvedAddress",
                    json!(state.resolved.map(|a| a.to_string())),
                ),
                ("Result.WindowEnd", json!(end)),
                ("Result.Sent", json!(s.sent)),
                ("Result.Received", json!(s.received)),
                ("Result.Lost", json!(s.lost)),
                ("Result.Errors", json!(s.errors)),
                ("Result.MinimumRTT", json!(s.min.unwrap_or(0))),
                ("Result.AverageRTT", json!(s.avg)),
                ("Result.MaximumRTT", json!(s.max)),
                ("Result.P95RTT", json!(s.p95)),
                ("Result.P99RTT", json!(s.p99)),
                ("Result.Jitter", json!(s.jitter)),
                (
                    "Result.Degraded",
                    json!(s.degraded(c.latency_threshold, c.loss_threshold)),
                ),
                ("Result.DNSTime", json!(state.fetch.map(|f| micros(f.dns)))),
                (
                    "Result.ConnectTime",
                    json!(state.fetch.map(|f| micros(f.connect))),
                ),
                ("Result.TLSTime", json!(state.fetch.map(|f| micros(f.tls)))),
                ("Result.StatusCode", json!(state.fetch.map(|f| f.status))),
            ] {
                put(&format!("{p}{k}"), val);
            }
        }

        let c = &self.collector;
        // The bootstrap command decides both when it is configured, so
        // what is reported is what the agent is doing, not the file.
        match &c.bootstrapped {
            Some(url) => {
                put("Collector.Enable", json!(true));
                put("Collector.URL", text(url));
            }
            None => {
                put("Collector.Enable", json!(cfg.collector.enable));
                put(
                    "Collector.URL",
                    text(&crate::web::without_userinfo(&cfg.collector.url)),
                );
            }
        }
        put("Collector.Status", json!(c.status));
        put(
            "Collector.LastDelivery",
            json!(c.last_delivery.map(datetime)),
        );
        put("Collector.PendingWindows", json!(c.pending));
        put("Collector.DroppedWindows", json!(c.dropped));
        if let Some(p) = &self.pack {
            for (k, v) in p.iter() {
                put(k, v.clone());
            }
        }
        r
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::stats::Window;

    pub fn vantage() -> Vantage {
        Vantage {
            interface: Some("eth1".into()),
            mac: Some("02:00:00:aa:bb:cc".into()),
            address: Some("192.168.1.2".parse().unwrap()),
            address_scope: Some("Private"),
            resolver: None,
            resolver_source: Some("None"),
            gateway: Some("192.168.1.1".parse().unwrap()),
            gateway_v6: None,
            icmp: "Datagram",
            interface_v6: Some("eth1".into()),
            address_v6: Some("2001:db8::2".parse().unwrap()),
            address_v6_scope: Some("Global"),
            icmpv6: "Raw",
            path_trace: "ErrorQueue",
            usp_broker: true,
        }
    }

    #[test]
    fn datetime_is_utc_iso8601() {
        assert_eq!(datetime(0), "1970-01-01T00:00:00Z");
        assert_eq!(datetime(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(datetime(951_782_400), "2000-02-29T00:00:00Z");
    }

    pub fn closed(cfg: Config, targets: Vec<(State, Summary)>) -> Closed {
        Closed {
            end: 1_700_000_000,
            config: Arc::new(cfg),
            vantage: Arc::new(vantage()),
            targets,
            collector: CollectorState {
                status: "Delivering",
                last_delivery: Some(1_700_000_000),
                pending: 0,
                dropped: 0,
                bootstrapped: None,
            },
            pack: None,
        }
    }

    #[test]
    fn a_bootstrapped_collector_is_the_one_reported() {
        let cfg = Config::parse(
            r#"{"Collector":{"Enable":false,"URL":"http://unset.invalid/r"},
                "Bootstrap":{"CollectorURLCommand":["true"]}}"#,
        )
        .unwrap();
        let mut c = closed(cfg, vec![]);
        c.collector.bootstrapped = Some("https://c.example/r".into());
        let r = c.bulk_data();
        let g = |k: &str| r["Report"][0][format!("{ROOT}{k}")].clone();
        assert_eq!(g("Collector.Enable"), true);
        assert_eq!(g("Collector.URL"), "https://c.example/r");
    }

    #[test]
    fn a_started_report_carries_no_results() {
        let cfg = Config::parse(r#"{"Target":[{"Alias":"bng","Type":"ICMP","Host":"192.0.2.1"}]}"#)
            .unwrap();
        let state = State {
            status: "Measuring",
            method: "ICMPv4Datagram".into(),
            resolved: None,
            fetch: None,
        };
        let r = closed(cfg, vec![(state, Summary::default())]).started_report();
        let keys: Vec<&String> = r.as_object().unwrap().keys().collect();
        assert!(keys.iter().all(|k| !k.contains(".Result.")));
        assert_eq!(r[format!("{ROOT}Target.1.Alias")], "bng");
        assert_eq!(r[format!("{ROOT}Vantage.ICMPv4Method")], "Datagram");
        assert_eq!(r["CollectionTime"], 1_700_000_000);
    }

    #[test]
    fn bulk_data_uses_model_names() {
        let cfg = Config::parse(
            r#"{"Target":[{"Alias":"bng","Type":"ICMP","Host":"192.0.2.1","LatencyThreshold":6000}],
                "Collector":{"Enable":true,"URL":"http://[2001:db8::9]/r","Token":"secret"}}"#,
        )
        .unwrap();
        let mut w = Window::default();
        w.record_rtt(5_000);
        w.record_rtt(7_000);
        let state = State {
            status: "Measuring",
            method: "ICMPv4Datagram".into(),
            resolved: Some("192.0.2.1".parse().unwrap()),
            fetch: None,
        };
        let r = closed(cfg, vec![(state, w.take())]).bulk_data();
        let r = &r["Report"][0];
        let g = |k: &str| r[format!("{ROOT}{k}")].clone();
        assert_eq!(r["CollectionTime"], 1_700_000_000);
        assert_eq!(g("Status"), "Enabled");
        assert_eq!(g("Target.1.Alias"), "bng");
        assert_eq!(g("Target.1.Type"), "ICMP");
        assert_eq!(g("Target.1.Method"), "ICMPv4Datagram");
        assert_eq!(g("Target.1.Result.AverageRTT"), 6_000);
        assert_eq!(g("Target.1.Result.WindowEnd"), "2023-11-14T22:13:20Z");
        assert_eq!(g("Target.1.Result.Degraded"), true);
        assert_eq!(g("Vantage.ICMPv4Method"), "Datagram");
        assert_eq!(g("Vantage.IPv6Address"), "2001:db8::2");
        assert_eq!(g("Collector.Status"), "Delivering");
        assert!(r.get(format!("{ROOT}Vantage.Resolver")).is_none());
        assert!(
            !r.to_string().contains("secret"),
            "the token never leaves the agent"
        );
    }
}
