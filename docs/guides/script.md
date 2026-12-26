# Script

For a gateway that can run neither. [`script/reflex.sh`](https://github.com/ispx-limited/reflex/tree/main/script/reflex.sh)
runs what the packs name, with the gateway's own busybox and tools, and
sends the output as it is. It has no probes, no USP and no path trace, and
takes no settings from the collector: it reads the gateway and its Wi-Fi,
and nothing about the line.

The output is read on the ISP's side, by `reflex receive`.
It parses each report with the same packs and posts it to the collector as
the agent's own, so a collector needs no change. A test holds the two to
the same values. It keeps no credentials: each gateway's own is passed on
to the collector, and a report the collector refuses is one the gateway
sends again.

## The receiver

```bash
docker run -p 8081:8081 ghcr.io/ispx-limited/reflex-receiver:<version> \
  --collector https://collector.isp.example/reports
```

It listens with plain HTTP, so put a TLS proxy in front of it. It remembers
each gateway's last report in memory, so run one, or send a gateway always
to the same one.

## On the gateway

Run `sh reflex.sh CONFIG` with a file of plain lines:

```
report https://receiver.isp.example/
credential <this gateway's own>
device <its serial number>
recipe /etc/reflex/reflex-linux.recipe
window 300
```

A release carries `reflex.sh` and a recipe for each set of packs,
`reflex-linux.recipe` and `reflex-linux-broadcom-wl.recipe`. These are the
files the cpecontainers
[loader](https://github.com/cpecontainers/script-template) fetches, checks
against the ISP's signature and runs, so the firmware only has to carry
the loader.
