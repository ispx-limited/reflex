//! reflex as a TR-369 USP Service: it connects to the gateway's USP Broker
//! over its Unix domain socket, registers `Device.X_ISPX-CO_Reflex.`, and
//! answers what the Broker forwards from Controllers.
//!
//! The conversation, as obuspa runs it: the Service sends its UDS
//! handshake first (the Broker answers only after), then Register. The
//! Broker follows with GetSupportedDM for the registered path, a Get of
//! `Device.LocalAgent.Subscription.` to sync subscriptions, Adds there
//! for each Controller subscription that reaches this model, and
//! GetInstances before most operations. Events and OperationComplete are
//! sent only against those subscriptions, with the subscription's ID.
//! A disconnect deregisters everything, so each connection registers
//! afresh and starts with no subscriptions.

use super::model::{
    self, ERR_COMMAND_FAILURE, ERR_INVALID_ARGUMENTS, ERR_INVALID_PATH, ERR_NOT_CREATABLE,
};
use super::pb::{self, Value, Writer};
use super::uds;
use crate::agent::{Agent, Notice};
use crate::config::{AddrFamily, Kind};
use crate::report::{micros, ROOT};
use std::io;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// UDS endpoint IDs carry exactly two colons (obuspa refuses others).
const ENDPOINT: &str = "os::reflex";
const RECORD_VERSION: &str = "1.3";
const DATA_MODEL_URI: &str = "urn:ispx-co:reflex-1-0-0";
const SUBS: &str = "Device.LocalAgent.Subscription.";

// USP message types (usp-msg-1-5.proto, Header.MsgType).
const ERROR: u64 = 0;
const GET: u64 = 1;
const GET_RESP: u64 = 2;
const NOTIFY: u64 = 3;
const SET: u64 = 4;
const SET_RESP: u64 = 5;
const OPERATE: u64 = 6;
const OPERATE_RESP: u64 = 7;
const ADD: u64 = 8;
const ADD_RESP: u64 = 9;
const DELETE: u64 = 10;
const DELETE_RESP: u64 = 11;
const GET_SUPPORTED_DM: u64 = 12;
const GET_SUPPORTED_DM_RESP: u64 = 13;
const GET_INSTANCES: u64 = 14;
const GET_INSTANCES_RESP: u64 = 15;
const REGISTER: u64 = 19;
const REGISTER_RESP: u64 = 20;

/// A Controller's subscription, as the Broker added it to this Service's
/// `Device.LocalAgent.Subscription.{i}.`.
#[derive(Debug, Clone, Default)]
struct Sub {
    instance: usize,
    params: Vec<(String, String)>,
}

impl Sub {
    fn get(&self, k: &str) -> &str {
        self.params
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }

    /// Whether the subscription asks for `notif_type` on `path` (an event
    /// or command path).
    fn wants(&self, notif_type: &str, path: &str) -> bool {
        self.get("NotifType") == notif_type
            && self.get("Enable") != "false"
            && self.get("Enable") != "0"
            && self
                .get("ReferenceList")
                .split(',')
                .any(|r| model::matches(r.trim(), path))
    }
}

/// An Add of one object: the instance made, or an error code and text.
type AddResult = Result<model::Instance, (u32, String)>;

struct Link {
    stream: UnixStream,
    broker: String,
}

pub struct Service {
    agent: Arc<Mutex<Agent>>,
    link: Mutex<Option<Link>>,
    subs: Mutex<Vec<Sub>>,
    next_id: AtomicU64,
}

/// Starts the Service on its own thread. It connects when the Broker's
/// socket exists and reconnects when the Broker restarts.
fn spawn(agent: Arc<Mutex<Agent>>, socket: Option<String>) -> Arc<Service> {
    let s = Arc::new(Service {
        agent,
        link: Mutex::new(None),
        subs: Mutex::new(Vec::new()),
        next_id: AtomicU64::new(1),
    });
    let t = s.clone();
    thread::Builder::new()
        .name("usp".into())
        .stack_size(256 * 1024)
        .spawn(move || t.run(socket.as_deref()))
        .expect("usp thread");
    s
}

fn record(from: &str, to: &str, msg: &[u8]) -> Vec<u8> {
    let mut w = Writer::default();
    w.str(1, RECORD_VERSION)
        .str(2, to)
        .str(3, from)
        .msg(7, |n| {
            n.bytes(2, msg);
        });
    w.buf
}

fn message(id: &str, ty: u64, body: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut w = Writer::default();
    w.msg(1, |h| {
        h.str(1, id).uint(2, ty);
    })
    .msg(2, body);
    w.buf
}

fn error_msg(id: &str, code: u32, msg: &str, params: &[(String, u32, String)]) -> Vec<u8> {
    message(id, ERROR, |b| {
        b.msg(3, |e| {
            e.fixed32(1, code).str(2, msg);
            for (p, c, m) in params {
                e.msg(3, |pe| {
                    pe.str(1, p).fixed32(2, *c).str(3, m);
                });
            }
        });
    })
}

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed USP message")
}

impl Service {
    fn run(&self, fixed: Option<&str>) {
        let mut said = false;
        loop {
            let socket = fixed.unwrap_or_else(|| {
                crate::caps::BROKER_SOCKETS
                    .into_iter()
                    .find(|p| std::path::Path::new(p).exists())
                    .unwrap_or(crate::caps::BROKER_SOCKETS[0])
            });
            match self.session(socket) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound && said => {}
                Err(e) => {
                    eprintln!("reflex: usp: {socket}: {e}");
                    said = e.kind() == io::ErrorKind::NotFound;
                }
            }
            *self.link.lock().unwrap() = None;
            self.subs.lock().unwrap().clear();
            thread::sleep(Duration::from_secs(10));
        }
    }

    fn id(&self) -> String {
        format!("reflex-{}", self.next_id.fetch_add(1, Ordering::Relaxed))
    }

    fn send(&self, msg: &[u8]) -> io::Result<()> {
        let mut l = self.link.lock().unwrap();
        let l = l
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "no broker"))?;
        let rec = record(ENDPOINT, &l.broker, msg);
        uds::send(&mut l.stream, &[(uds::RECORD, &rec)])
    }

    fn session(&self, socket: &str) -> io::Result<()> {
        let mut s = UnixStream::connect(socket)?;
        uds::send(&mut s, &[(uds::HANDSHAKE, ENDPOINT.as_bytes())])?;
        let broker = loop {
            let frame = uds::recv(&mut s)?;
            if let Some((_, v)) = frame.iter().find(|(t, _)| *t == uds::HANDSHAKE) {
                break String::from_utf8_lossy(v).into_owned();
            }
            if let Some((_, v)) = frame.iter().find(|(t, _)| *t == uds::ERROR) {
                return Err(io::Error::other(String::from_utf8_lossy(v).into_owned()));
            }
        };
        *self.link.lock().unwrap() = Some(Link {
            stream: s.try_clone()?,
            broker: broker.clone(),
        });
        let reg = message(&self.id(), REGISTER, |b| {
            b.msg(1, |r| {
                r.msg(10, |reg| {
                    reg.msg(2, |p| {
                        p.str(1, ROOT);
                    });
                });
            });
        });
        self.send(&reg)?;
        eprintln!("reflex: usp: connected to {broker}, registering {ROOT}");
        loop {
            for (t, v) in uds::recv(&mut s)? {
                match t {
                    uds::RECORD => self.on_record(&v)?,
                    uds::ERROR => {
                        return Err(io::Error::other(String::from_utf8_lossy(&v).into_owned()))
                    }
                    _ => {}
                }
            }
        }
    }

    fn on_record(&self, rec: &[u8]) -> io::Result<()> {
        let r = pb::fields(rec).map_err(|_| bad())?;
        let Some(nsc) = pb::get(&r, 7) else {
            // Connect and session records carry nothing this Service needs.
            return Ok(());
        };
        let nsc = pb::fields(nsc.bytes()).map_err(|_| bad())?;
        let payload = pb::get(&nsc, 2).map(Value::bytes).unwrap_or(&[]);
        let msg = pb::fields(payload).map_err(|_| bad())?;
        let header =
            pb::fields(pb::get(&msg, 1).map(Value::bytes).unwrap_or(&[])).map_err(|_| bad())?;
        let id = pb::get(&header, 1)
            .map(Value::str)
            .unwrap_or("")
            .to_string();
        let ty = pb::get(&header, 2).map(Value::uint).unwrap_or(0);
        let body =
            pb::fields(pb::get(&msg, 2).map(Value::bytes).unwrap_or(&[])).map_err(|_| bad())?;
        if ty == REGISTER_RESP || ty == ERROR {
            self.on_answer(ty, &body);
            return Ok(());
        }
        let Some(req) = pb::get(&body, 1) else {
            return Ok(()); // responses to Notify do not come; nothing else is expected
        };
        let req = pb::fields(req.bytes()).map_err(|_| bad())?;
        let reply = match ty {
            GET => pb::get(&req, 1).map(|g| self.get(&id, g.bytes())),
            GET_SUPPORTED_DM => pb::get(&req, 2).map(|g| self.gsdm(&id, g.bytes())),
            GET_INSTANCES => pb::get(&req, 3).map(|g| self.instances(&id, g.bytes())),
            SET => pb::get(&req, 4).map(|g| self.set(&id, g.bytes())),
            ADD => pb::get(&req, 5).map(|g| self.add(&id, g.bytes())),
            DELETE => pb::get(&req, 6).map(|g| self.delete(&id, g.bytes())),
            OPERATE => pb::get(&req, 7).map(|g| self.operate(&id, g.bytes())),
            _ => None,
        }
        .unwrap_or_else(|| error_msg(&id, 7001, "message not supported", &[]));
        self.send(&reply)
    }

    fn on_answer(&self, ty: u64, body: &[(u32, Value<'_>)]) {
        if ty == ERROR {
            let e = pb::get(body, 3)
                .and_then(|e| pb::fields(e.bytes()).ok())
                .unwrap_or_default();
            eprintln!(
                "reflex: usp: broker error {}: {}",
                pb::get(&e, 1).map(Value::uint).unwrap_or(0),
                pb::get(&e, 2).map(Value::str).unwrap_or("")
            );
            return;
        }
        let ok = registered(body).unwrap_or(false);
        if ok {
            eprintln!("reflex: usp: registered {ROOT}");
        } else {
            eprintln!("reflex: usp: registration of {ROOT} refused");
        }
    }

    fn subs_values(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for s in self.subs.lock().unwrap().iter() {
            for (k, v) in &s.params {
                out.push((format!("{SUBS}{}.{k}", s.instance), v.clone()));
            }
        }
        out
    }

    fn get(&self, id: &str, g: &[u8]) -> Vec<u8> {
        let f = pb::fields(g).unwrap_or_default();
        let paths: Vec<String> = pb::all(&f, 1).map(|v| v.str().to_string()).collect();
        let model_values = model::values(&self.agent.lock().unwrap());
        let subs_values = self.subs_values();
        message(id, GET_RESP, |b| {
            b.msg(2, |r| {
                r.msg(1, |gr| {
                    for p in &paths {
                        let res = if p.starts_with(SUBS) {
                            Ok(subs_values
                                .iter()
                                .filter(|(k, _)| model::matches(p, k))
                                .map(|(k, v)| {
                                    let (o, n) = k.rsplit_once('.').unwrap();
                                    (format!("{o}."), n.to_string(), v.clone())
                                })
                                .collect())
                        } else {
                            model::get(&model_values, p)
                        };
                        gr.msg(1, |rpr| {
                            rpr.str(1, p);
                            match res {
                                Err(code) => {
                                    rpr.fixed32(2, code).str(3, "invalid path");
                                }
                                Ok(found) => {
                                    let mut i = 0;
                                    while i < found.len() {
                                        let obj = &found[i].0;
                                        let n =
                                            found[i..].iter().take_while(|x| &x.0 == obj).count();
                                        rpr.msg(4, |res| {
                                            res.str(1, obj);
                                            for (_, k, v) in &found[i..i + n] {
                                                res.entry(2, k, v);
                                            }
                                        });
                                        i += n;
                                    }
                                }
                            }
                        });
                    }
                });
            });
        })
    }

    fn gsdm(&self, id: &str, g: &[u8]) -> Vec<u8> {
        let f = pb::fields(g).unwrap_or_default();
        let paths: Vec<String> = pb::all(&f, 1).map(|v| v.str().to_string()).collect();
        message(id, GET_SUPPORTED_DM_RESP, |b| {
            b.msg(2, |r| {
                r.msg(2, |resp| {
                    for p in &paths {
                        resp.msg(1, |ror| {
                            ror.str(1, p);
                            let Some(objs) = model::supported(p) else {
                                ror.fixed32(2, ERR_INVALID_PATH).str(3, "invalid path");
                                return;
                            };
                            ror.str(4, DATA_MODEL_URI);
                            for o in objs {
                                ror.msg(5, |so| supported_object(so, o));
                            }
                        });
                    }
                });
            });
        })
    }

    fn instances(&self, id: &str, g: &[u8]) -> Vec<u8> {
        let f = pb::fields(g).unwrap_or_default();
        let paths: Vec<String> = pb::all(&f, 1).map(|v| v.str().to_string()).collect();
        let agent = self.agent.lock().unwrap();
        let subs = self.subs.lock().unwrap();
        message(id, GET_INSTANCES_RESP, |b| {
            b.msg(2, |r| {
                r.msg(3, |resp| {
                    for p in &paths {
                        let res = if p.starts_with(SUBS) {
                            Ok(subs
                                .iter()
                                .map(|s| {
                                    (
                                        format!("{SUBS}{}.", s.instance),
                                        vec![("ID".to_string(), s.get("ID").to_string())],
                                    )
                                })
                                .filter(|(k, _)| model::matches(p, k))
                                .collect())
                        } else {
                            model::instances(&agent, p)
                        };
                        resp.msg(1, |rpr| {
                            rpr.str(1, p);
                            match res {
                                Err(code) => {
                                    rpr.fixed32(2, code).str(3, "invalid path");
                                }
                                Ok(found) => {
                                    for (path, keys) in found {
                                        rpr.msg(4, |ci| {
                                            ci.str(1, &path);
                                            for (k, v) in keys {
                                                ci.entry(2, &k, &v);
                                            }
                                        });
                                    }
                                }
                            }
                        });
                    }
                });
            });
        })
    }

    /// Set is all or nothing whatever `allow_partial` says: the agent's
    /// configuration is one document, validated whole.
    fn set(&self, id: &str, g: &[u8]) -> Vec<u8> {
        let f = pb::fields(g).unwrap_or_default();
        let mut agent = self.agent.lock().unwrap();
        let values = model::values(&agent);
        let mut settings = Vec::new();
        let mut results = Vec::new();
        for uo in pb::all(&f, 2) {
            let uo = pb::fields(uo.bytes()).unwrap_or_default();
            let obj = pb::get(&uo, 1).map(Value::str).unwrap_or("").to_string();
            let mut insts: Vec<String> = values
                .iter()
                .filter(|(p, _)| model::matches(&obj, p))
                .map(|(p, _)| format!("{}.", p.rsplit_once('.').unwrap().0))
                .filter(|o| {
                    model::schema_path(o) == model::schema_path(&obj).replace(".*.", ".{i}.")
                })
                .collect();
            insts.sort();
            insts.dedup();
            if insts.is_empty() {
                return error_msg(id, ERR_INVALID_PATH, "object does not exist", &[]);
            }
            let ps: Vec<(String, String)> = pb::all(&uo, 2)
                .map(|s| {
                    let s = pb::fields(s.bytes()).unwrap_or_default();
                    (
                        pb::get(&s, 1).map(Value::str).unwrap_or("").to_string(),
                        pb::get(&s, 2).map(Value::str).unwrap_or("").to_string(),
                    )
                })
                .collect();
            for i in &insts {
                for (k, v) in &ps {
                    settings.push((format!("{i}{k}"), v.clone()));
                }
            }
            results.push((obj, insts, ps));
        }
        let cfg = match model::set(&agent.config, &settings) {
            Ok(c) => c,
            Err(e) => {
                let params: Vec<(String, u32, String)> = e
                    .param
                    .iter()
                    .map(|p| (p.clone(), e.code, e.msg.clone()))
                    .collect();
                return error_msg(id, e.code, &e.msg, &params);
            }
        };
        if let Err(e) = agent.apply(cfg) {
            return error_msg(id, model::ERR_INTERNAL, &e, &[]);
        }
        message(id, SET_RESP, |b| {
            b.msg(2, |r| {
                r.msg(4, |sr| {
                    for (obj, insts, ps) in &results {
                        sr.msg(1, |uor| {
                            uor.str(1, obj).msg(2, |st| {
                                st.msg(2, |ok| {
                                    for i in insts {
                                        ok.msg(1, |uir| {
                                            uir.str(1, i);
                                            for (k, v) in ps {
                                                uir.entry(3, k, v);
                                            }
                                        });
                                    }
                                });
                            });
                        });
                    }
                });
            });
        })
    }

    fn add(&self, id: &str, g: &[u8]) -> Vec<u8> {
        let f = pb::fields(g).unwrap_or_default();
        let mut out: Vec<(String, AddResult)> = Vec::new();
        for co in pb::all(&f, 2) {
            let co = pb::fields(co.bytes()).unwrap_or_default();
            let path = pb::get(&co, 1).map(Value::str).unwrap_or("").to_string();
            let settings: Vec<(String, String)> = pb::all(&co, 2)
                .map(|s| {
                    let s = pb::fields(s.bytes()).unwrap_or_default();
                    (
                        pb::get(&s, 1).map(Value::str).unwrap_or("").to_string(),
                        pb::get(&s, 2).map(Value::str).unwrap_or("").to_string(),
                    )
                })
                .collect();
            let res = if path == SUBS {
                let mut subs = self.subs.lock().unwrap();
                let instance = subs.iter().map(|s| s.instance).max().unwrap_or(0) + 1;
                let id_value = settings
                    .iter()
                    .find(|(k, _)| k == "ID")
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default();
                subs.push(Sub {
                    instance,
                    params: settings,
                });
                Ok((
                    format!("{SUBS}{instance}."),
                    vec![("ID".to_string(), id_value)],
                ))
            } else if path == format!("{ROOT}Target.") {
                let mut agent = self.agent.lock().unwrap();
                match model::add_target(&agent.config, &settings) {
                    Ok((cfg, n)) => {
                        let alias = cfg.target[n - 1].alias.clone();
                        agent
                            .apply(cfg)
                            .map(|_| {
                                (
                                    format!("{ROOT}Target.{n}."),
                                    vec![("Alias".to_string(), alias)],
                                )
                            })
                            .map_err(|e| (model::ERR_INTERNAL, e))
                    }
                    Err(e) => Err((e.code, e.msg)),
                }
            } else {
                Err((ERR_NOT_CREATABLE, "object is not creatable".to_string()))
            };
            out.push((path, res));
        }
        message(id, ADD_RESP, |b| {
            b.msg(2, |r| {
                r.msg(5, |ar| {
                    for (path, res) in &out {
                        ar.msg(1, |cor| {
                            cor.str(1, path).msg(2, |st| match res {
                                Ok((inst, keys)) => {
                                    st.msg(2, |ok| {
                                        ok.str(1, inst);
                                        for (k, v) in keys {
                                            ok.entry(3, k, v);
                                        }
                                    });
                                }
                                Err((code, msg)) => {
                                    st.msg(1, |e| {
                                        e.fixed32(1, *code).str(2, msg);
                                    });
                                }
                            });
                        });
                    }
                });
            });
        })
    }

    fn delete(&self, id: &str, g: &[u8]) -> Vec<u8> {
        let f = pb::fields(g).unwrap_or_default();
        let paths: Vec<String> = pb::all(&f, 2).map(|v| v.str().to_string()).collect();
        let mut out = Vec::new();
        for p in &paths {
            let affected: Vec<String> = if p.starts_with(SUBS) {
                let mut subs = self.subs.lock().unwrap();
                let gone: Vec<String> = subs
                    .iter()
                    .map(|s| format!("{SUBS}{}.", s.instance))
                    .filter(|k| {
                        model::matches(p, k) && model::schema_path(k) == format!("{SUBS}{{i}}.")
                    })
                    .collect();
                subs.retain(|s| !gone.contains(&format!("{SUBS}{}.", s.instance)));
                gone
            } else {
                let mut agent = self.agent.lock().unwrap();
                let rows: Vec<usize> = (1..=agent.config.target.len())
                    .filter(|i| {
                        model::matches(p, &format!("{ROOT}Target.{i}."))
                            && p.starts_with(&format!("{ROOT}Target."))
                    })
                    .collect();
                if !rows.is_empty() {
                    let cfg = model::delete_targets(&agent.config, &rows);
                    if let Err(e) = agent.apply(cfg) {
                        eprintln!("reflex: usp: delete: {e}");
                    }
                }
                rows.iter().map(|i| format!("{ROOT}Target.{i}.")).collect()
            };
            out.push((p.clone(), affected));
        }
        message(id, DELETE_RESP, |b| {
            b.msg(2, |r| {
                r.msg(6, |dr| {
                    for (p, affected) in &out {
                        dr.msg(1, |dor| {
                            dor.str(1, p).msg(2, |st| {
                                st.msg(2, |ok| {
                                    for a in affected {
                                        ok.str_item(1, a);
                                    }
                                });
                            });
                        });
                    }
                });
            });
        })
    }

    fn operate(self: &Service, id: &str, g: &[u8]) -> Vec<u8> {
        let f = pb::fields(g).unwrap_or_default();
        let command = pb::get(&f, 1).map(Value::str).unwrap_or("").to_string();
        let key = pb::get(&f, 2).map(Value::str).unwrap_or("").to_string();
        let args = pb::map(&f, 4);
        let failure = |code: u32, msg: &str| {
            message(id, OPERATE_RESP, |b| {
                b.msg(2, |r| {
                    r.msg(7, |or| {
                        or.msg(1, |res| {
                            res.str(1, &command).msg(4, |cf| {
                                cf.fixed32(1, code).str(2, msg);
                            });
                        });
                    });
                });
            })
        };
        let arg = |name: &str| {
            args.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| *v)
                .unwrap_or("")
        };
        // Each command checks its arguments here, so a bad call fails in
        // the OperateResp, and runs on its own thread, so the Broker's
        // next request is not kept waiting; the result goes out as
        // OperationComplete.
        type Job = Box<dyn FnOnce() -> Vec<(String, String)> + Send>;
        let (job, stack): (Job, usize) = match command.strip_prefix(ROOT) {
            Some("ProbeNow()") => {
                let target = arg("Target");
                let (t, resolver) = {
                    let agent = self.agent.lock().unwrap();
                    let found = model::target_index(&format!("{}.", target.trim_end_matches('.')))
                        .and_then(|i| agent.config.target.get(i.wrapping_sub(1)).cloned());
                    (found, agent.resolver())
                };
                let Some(t) = t else {
                    return failure(ERR_INVALID_ARGUMENTS, "Target is not a Target row");
                };
                let stack = crate::probe::stack_for(t.kind);
                let job: Job = Box::new(move || {
                    let (status, rtt) = crate::probe::once(&t, resolver);
                    let rtt = rtt.map(|d| micros(d).to_string()).unwrap_or_default();
                    owned(vec![("Status", status.to_string()), ("RTT", rtt)])
                });
                (job, stack)
            }
            Some("HTTPTest()") => {
                let url = match crate::web::parse_url(arg("URL")) {
                    Ok(u) => u,
                    Err(e) => return failure(ERR_INVALID_ARGUMENTS, &format!("URL: {e}")),
                };
                let family = match arg("ProtocolVersion") {
                    "" | "Any" => AddrFamily::Any,
                    "IPv4" => AddrFamily::Ipv4,
                    "IPv6" => AddrFamily::Ipv6,
                    _ => {
                        return failure(
                            ERR_INVALID_ARGUMENTS,
                            "ProtocolVersion is Any, IPv4 or IPv6",
                        )
                    }
                };
                let timeout = match arg("Timeout") {
                    "" => 10_000,
                    v => match v.parse::<u64>() {
                        Ok(ms) if (100..=60_000).contains(&ms) => ms,
                        _ => return failure(ERR_INVALID_ARGUMENTS, "Timeout is 100 to 60000"),
                    },
                };
                let job: Job = Box::new(move || {
                    let (status, p) = match crate::web::fetch(
                        &url,
                        family,
                        0,
                        Duration::from_millis(timeout),
                        &crate::web::GET,
                    ) {
                        Ok(p) => ("Complete", p),
                        Err(f) => (f.status, f.phases),
                    };
                    let code = if p.status == 0 {
                        String::new()
                    } else {
                        p.status.to_string()
                    };
                    owned(vec![
                        ("Status", status.to_string()),
                        ("StatusCode", code),
                        ("DNSTime", micros(p.dns).to_string()),
                        ("ConnectTime", micros(p.connect).to_string()),
                        ("TLSTime", micros(p.tls).to_string()),
                        ("TimeToFirstByte", micros(p.ttfb).to_string()),
                        ("TotalTime", micros(p.total).to_string()),
                        ("BytesReceived", p.bytes.to_string()),
                    ])
                });
                (job, crate::probe::stack_for(Kind::Http))
            }
            Some("PathTrace()") => {
                let host = arg("Host").to_string();
                if host.is_empty() {
                    return failure(ERR_INVALID_ARGUMENTS, "Host is required");
                }
                let family = match arg("ProtocolVersion") {
                    "" | "Any" => AddrFamily::Any,
                    "IPv4" => AddrFamily::Ipv4,
                    "IPv6" => AddrFamily::Ipv6,
                    _ => {
                        return failure(
                            ERR_INVALID_ARGUMENTS,
                            "ProtocolVersion is Any, IPv4 or IPv6",
                        )
                    }
                };
                let num = |name: &str, lo: u64, hi: u64, default: u64| match arg(name) {
                    "" => Some(default),
                    v => v.parse::<u64>().ok().filter(|n| (lo..=hi).contains(n)),
                };
                let (Some(max_hops), Some(probes), Some(timeout)) = (
                    num("MaxHops", 1, 64, 30),
                    num("ProbesPerHop", 1, 10, 3),
                    num("Timeout", 100, 10_000, 1000),
                ) else {
                    return failure(
                        ERR_INVALID_ARGUMENTS,
                        "MaxHops is 1 to 64, ProbesPerHop 1 to 10, Timeout 100 to 10000",
                    );
                };
                let job: Job = Box::new(move || {
                    let Some(dst) = crate::addr::resolve(&host, 0, family) else {
                        return owned(vec![("Status", "Error_CannotResolveHostName".to_string())]);
                    };
                    let t = crate::probe::trace::trace(
                        dst,
                        max_hops as u8,
                        probes as u32,
                        Duration::from_millis(timeout),
                    );
                    let mut out = owned(vec![
                        ("Status", t.status.to_string()),
                        ("ResolvedAddress", dst.ip().to_string()),
                    ]);
                    for (i, h) in t.hops.iter().enumerate() {
                        let us = |d: Option<Duration>| {
                            d.map(|d| micros(d).to_string()).unwrap_or_default()
                        };
                        let n = i + 1;
                        for (k, v) in [
                            ("Host", String::new()),
                            (
                                "Address",
                                h.address.map(|a| a.to_string()).unwrap_or_default(),
                            ),
                            ("Sent", h.sent.to_string()),
                            ("Lost", h.lost.to_string()),
                            ("MinimumRTT", us(h.min())),
                            ("AverageRTT", us(h.avg())),
                            ("MaximumRTT", us(h.max())),
                        ] {
                            out.push((format!("Hop.{n}.{k}"), v));
                        }
                    }
                    out
                });
                (job, 128 * 1024)
            }
            _ => return failure(ERR_COMMAND_FAILURE, "command not supported by this build"),
        };
        let me = self.self_arc();
        let (cmd, k) = (command.clone(), key.clone());
        thread::Builder::new()
            .name("command".into())
            .stack_size(stack)
            .spawn(move || {
                let out = job();
                let out: Vec<(&str, &str)> =
                    out.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                me.operation_complete(&cmd, &k, &out);
            })
            .ok();
        message(id, OPERATE_RESP, |b| {
            b.msg(2, |r| {
                r.msg(7, |or| {
                    or.msg(1, |res| {
                        res.str(1, &command).str(2, "Device.LocalAgent.Request.1");
                    });
                });
            });
        })
    }

    fn self_arc(&self) -> Arc<Service> {
        SELF.lock().unwrap().clone().expect("service registered")
    }

    fn notify(&self, notif_type: &str, path: &str, body: impl Fn(&mut Writer)) {
        let subs: Vec<String> = self
            .subs
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.wants(notif_type, path))
            .map(|s| s.get("ID").to_string())
            .collect();
        for sub_id in subs {
            let msg = message(&self.id(), NOTIFY, |b| {
                b.msg(1, |r| {
                    r.msg(8, |n| {
                        n.str(1, &sub_id);
                        body(n);
                    });
                });
            });
            if let Err(e) = self.send(&msg) {
                eprintln!("reflex: usp: notify: {e}");
            }
        }
    }

    fn operation_complete(&self, command: &str, key: &str, out: &[(&str, &str)]) {
        let (obj, name) = command
            .rsplit_once('.')
            .map(|(o, n)| (format!("{o}."), n))
            .unwrap_or_default();
        self.notify("OperationComplete", command, |n| {
            n.msg(7, |oc| {
                oc.str(1, &obj).str(2, name).str(3, key).msg(4, |oa| {
                    for (k, v) in out {
                        oa.entry(1, k, v);
                    }
                });
            });
        });
    }

    /// Sends a `Degraded!` or `Recovered!` event to every subscription
    /// that asks for it.
    pub fn event(&self, n: &Notice) {
        self.notify("Event", &format!("{}{}", n.obj_path, n.event), |w| {
            w.msg(3, |e| {
                e.str(1, &n.obj_path).str(2, n.event);
                for (k, v) in &n.args {
                    e.entry(3, k, v);
                }
            });
        });
    }
}

/// Whether a RegisterResp body accepted every path.
fn registered(body: &[(u32, Value<'_>)]) -> Option<bool> {
    let resp = pb::fields(pb::get(body, 2)?.bytes()).ok()?;
    let rr = pb::fields(pb::get(&resp, 10)?.bytes()).ok()?;
    let mut all = true;
    for res in pb::all(&rr, 1) {
        let res = pb::fields(res.bytes()).ok()?;
        let st = pb::fields(pb::get(&res, 2)?.bytes()).ok()?;
        all &= pb::get(&st, 2).is_some();
    }
    Some(all)
}

/// Command outputs with names the job owns.
fn owned(v: Vec<(&str, String)>) -> Vec<(String, String)> {
    v.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// The one Service of the process, for command threads that outlive the
/// request that started them.
static SELF: Mutex<Option<Arc<Service>>> = Mutex::new(None);

/// Starts the Service against `socket`, or, without one, against the
/// first of the paths a Broker is found at (`caps::BROKER_SOCKETS`): the
/// host's `/var/run/usp` or the `/run/usp` an app environment mounts.
pub fn start(agent: Arc<Mutex<Agent>>, socket: Option<String>) -> Arc<Service> {
    let s = spawn(agent, socket);
    *SELF.lock().unwrap() = Some(s.clone());
    s
}

fn supported_object(so: &mut Writer, o: &model::Object) {
    so.str(1, o.path)
        .uint(2, u64::from(o.writable))
        .bool(3, o.multi);
    for c in o
        .commands
        .iter()
        .filter(|c| model::BUILT_COMMANDS.contains(&c.name))
    {
        so.msg(4, |sc| {
            sc.str(1, c.name);
            for a in c.inputs {
                sc.str_item(2, a);
            }
            for a in c.outputs {
                sc.str_item(3, a);
            }
            sc.uint(4, if c.is_async { 2 } else { 1 });
        });
    }
    for e in o.events {
        so.msg(5, |se| {
            se.str(1, e.name);
            for a in e.args {
                se.str_item(2, a);
            }
        });
    }
    for p in o.params {
        so.msg(6, |sp| {
            // Value changes are not notified by this Service.
            sp.str(1, p.name)
                .uint(2, u64::from(p.writable))
                .uint(3, u64::from(p.ty))
                .uint(4, 2);
        });
    }
    if !o.unique_keys.is_empty() {
        so.msg(8, |uk| {
            for k in o.unique_keys {
                uk.str_item(1, k);
            }
        });
    }
}
