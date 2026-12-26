# Reporting over HTTP

A collector is any server that takes a POST and answers 2xx. reflex reports
to it once a window, and it is how a gateway with no USP Broker is told
what to measure.

## What a report holds

Each window is one Bulk Data `Report` entry: `CollectionTime` plus every
known parameter of the model by its full path, for example
`Device.X_ISPX-CO_Reflex.Target.1.Result.P95RTT`. Round trips are in
microseconds. The collector's token is never reported.

The data model is [docs/reflex-1-0-0.xml](https://github.com/ispx-limited/reflex/blob/main/docs/reflex-1-0-0.xml), a BBF
data model document validated against TR-181 2.21 in CI; the readable
form, [docs/data-model.md](../data-model.md), is generated from it by
`scripts/dm-doc.py`.

## History and outages

The agent keeps its last `HistoryWindows` windows in memory, and no more
than 2 MB of them: a pack's readings ride in every window, so a home
with many Wi-Fi clients keeps fewer windows rather than outgrowing its
container. When the collector is unreachable it keeps them, and when the
collector returns it sends every window it missed, oldest first, several
to a POST in one Bulk Data `Report` array. Windows older than the
history are dropped, and `Collector.DroppedWindows` counts them. Nothing
is written to flash, so the history survives a collector outage but not
a gateway reboot.

## What the collector tells the agent

Without a Controller the agent asks. At start, and after each window, it
sends a GET to the collector's own URL with the same credentials. A
collector that answers `200` with a JSON object is giving the agent its
settings, in the configuration file's own names:

```json
{
  "WindowSeconds": 300,
  "Target": [ { "Alias": "bng", "Type": "ICMP", "Host": "192.0.2.1", "Interval": 5 } ]
}
```

`Enable`, `WindowSeconds`, `HistoryWindows`, `Resolver` and `Target` can
come this way. They are validated like the file, applied without a
restart when they differ from what is running, and saved, so the agent
keeps them through a restart with the collector away. Where to report is
not among them: a collector cannot move an agent to another collector.
Any other answer (`204`, `404`, a server that only takes POSTs) leaves
the agent as it is, so a plain report receiver needs no change.

The agent also reports outside its windows twice. When it starts it
posts one report with its configuration and what it found on the
gateway and no results, so an install is confirmed in seconds and not a
window later. And on SIGTERM it closes the window early and delivers it
before it exits, so a clean stop loses nothing. A kill or a power cut
does lose the window in progress.

## Finding the collector

On a gateway managed over TR-069 with no USP Broker, the ACS cannot reach
the agent, but it can still decide, per gateway, where the agent reports
and as whom. The collector URL may carry credentials in its userinfo
(`https://device:secret@collector.example/reports`), sent as HTTP Basic
and never logged or reported. And the URL can come from a command
instead of the file:

```json
{
  "Target": [ { "Alias": "bng", "Type": "ICMP", "Host": "192.0.2.1" } ],
  "Bootstrap": { "CollectorURLCommand": ["/usr/bin/dm-client", "get", "Device.X_VENDOR_App.URL"] }
}
```

The command prints the URL, bare or as a one-member JSON object, which is
how firmware data-model clients print a value. So the ACS writes a
per-gateway URL into a parameter the firmware exposes to the app, and the
agent reads it back once per window: a URL the ACS changes or rotates
applies within one window, a rotation of credentials alone keeps the
agent's place in its history, and no URL means no push. `Bootstrap` is
read from the configuration file only. It is not in the data model, so a
USP Controller cannot set a command.

## A collector on a private address

A collector reached by a private address, or by a name only the
operator's network resolves, has no certificate a public CA would issue.
`Bootstrap.CollectorCA` takes the operator's own CA as PEM:

```json
{ "Bootstrap": { "CollectorCA": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n" } }
```

With it set, the collector is verified against that CA and nothing else,
so no public CA can stand in for it; probes of `https://` targets still
use the public roots. A CA that does not parse stops the agent at start.
Like the rest of `Bootstrap` it comes from the configuration file only.
It needs a build with TLS, which every released build has.
