# Packs: turning any gateway's command output into data

## 1. What it is

A small engine inside reflex that turns any command a gateway can run, or
any log it writes, into structured data, driven entirely by text files.
The idea is TextFSM's and TTP's; the constraint is reflex's: it runs inside
a gateway's container with about 7 MB of disk and 14 MB of memory, beside
vendor scripts that weigh tens of kilobytes.

Supporting a new chipset, a new command or a new log line is writing a
**pack**: text, never code, never a reflex release. Anything that reads
JSON can consume what a pack produces.

The goal for the person writing a pack: paste the output, mark the values,
run one command, see the data. Everything below serves that.

## 2. A pack

One folder per chipset or firmware family:

```
packs/broadcom-wl/
  pack.recipe          what to run or read, and how often: a cpecontainers recipe
  templates/
    sta.tpl            one template per collection ID prefix (sta.wl0 -> sta.tpl)
    airtime.tpl
    chanim.tpl
    syslog.tpl
  outputs              how parsed records become named values for each consumer
  samples/             real captured output, MACs and serials replaced
    sta.txt
    sta.json           what the template must produce from it
```

### pack.recipe: what to collect

A cpecontainers recipe (`cpecontainers/guides/formats.md`, "The recipe"),
line for line, so one file serves reflex and a cpecontainers script runner
alike:

```
cpecontainers-recipe 1
name broadcom-wl
each RADIO match /sys/class/net/wl[0-9] 4
each BSS match /sys/class/net/wl* 4
run sta.${BSS} 15 5 wl -i ${BSS} sta_info all
run airtime.${RADIO} 15 5 wl -i ${RADIO} bs_data
run chanim.${RADIO} 15 5 wl -i ${RADIO} chanim_stats
run dfs.${RADIO} 60 5 wl -i ${RADIO} dfs_status_all
run acs.${RADIO} 300 10 acs_cli2 -i ${RADIO} -R
follow syslog 15 /var/log/messages
```

`run ID EVERY TIMEOUT COMMAND ARG...` and `read ID EVERY PATH` are the
cpecontainers lines. `follow ID EVERY PATH` is new: read only what the
file gained since the last read (a rotated file is read from its start), so
a 2 MB log costs only its new lines. It is proposed upstream to
cpecontainers. The template for a collection is the one named after its ID
up to the first dot: `sta.wl0.1` is parsed by `templates/sta.tpl`.

A line may start with `optional`: it may have nothing to read on a given
gateway (a port with no link has no speed, a firmware has no `brctl`),
and its failing is then not a failed item. An `each VAR match` pattern
may carry a wildcard in any segment: `/sys/class/net/*/bridge` is every
interface that is a bridge.

A line format rather than YAML or TOML: the gateway carries no general
parser, the whole pack parser is a few dozen lines, and the recipe stays
the cpecontainers one.

### A template: the part that has to feel effortless

Paste real output and replace each value with a named placeholder:

```
<group name="station" key="mac">
[VER {{ _ }}] STA {{ mac | mac }}:
         chanspec {{ chanspec }} ({{ _ }})
         idle {{ idle_s | int }} seconds
         in network {{ connected_s | int }} seconds
         auth: {{ auth }}
         rate of last tx pkt: {{ tx_rate_kbps | int }} kbps - {{ _ }} kbps
         tx pkts retries: {{ retries | int }}
smoothed rssi: {{ signal_dbm | int }}
tx nrate
{{ mode | upper }} mcs {{ mcs | int }} Nss {{ nss | int }} {{ _ | rest }}
</group>
```

- A template line matches an input line when the literal text matches and
  every placeholder takes a value of its type. Leading whitespace is not
  significant.
- A `<group>` is a record. Its first line starts a new record; the other
  lines fill it in any order; lines that match nothing are skipped.
- `{{ _ }}` matches and discards.
- Typed placeholders, a fixed set: `word` (default: up to whitespace),
  `int`, `number`, `mac`, `ip`, `ipv4`, `hex`, `rest` (to end of line). Filters
  after `|`: `upper`, `lower`, `scale(0.001)`, `bits` (the number of bits
  set, an antenna mask as a count) and `join` (every match of a line that
  repeats within a record, as a list; a collector gets them comma
  separated) and `set(x)` (a fixed value in place of the matched text).

Tables, such as `bs_data` and `chanim_stats`:

```
<table name="airtime" key="mac" header="Station Address">
{{ mac | mac }} {{ phy_mbps | number }} {{ data_mbps | number }} {{ air_use | percent }} {{ data_use | percent }} {{ retries | percent }} {{ _ | rest }}
</table>
```

Logs: the same syntax applied to new lines, with counting:

```
<log name="disassoc">
{{ _ }} hostapd: {{ _ }} {{ iface }}: STA {{ mac | mac }} IEEE 802.11: disassociated
</log>
<count name="disassociations" by="mac" per="window"/>
```

Why typed placeholders and not regular expressions: a fixed set of
matchers is a few kilobytes of engine, where a regular-expression library is
hundreds; it is predictable in time on a slow CPU; and a template stays
readable by someone who has never written a regex. An escape hatch for a
pattern placeholders cannot express is a later decision, paid for by a
measured need.

### outputs: where the records go

Templates produce records and know nothing of consumers. `outputs` maps
them, one line each, `CONSUMER PATH FIELD`:

```
bulkdata WiFi.Station.{mac}.SignalStrength station.signal_dbm
bulkdata WiFi.Station.{mac}.TxRate station.tx_rate_kbps
bulkdata WiFi.Station.{mac}.AirtimeUse airtime.air_use
bulkdata WiFi.Station.{mac}.Disassociations disassociations
json all
```

`bulkdata` is reflex's HTTP exporter, TR-181 Bulk Data JSON, which Herder
ingests; `json all` hands the records as they are to anything that reads
JSON.

`{mac}` in a path is the record's key; reflex gives each key a stable
instance number, held for a day after the key disappears. When an object
is full, the key seen longest ago gives up its number.

No line is read more often than a report is sent: only its last reading
of a window would travel, so an interval shorter than the window means
once a window, taken as the window closes. A value is in the report for
the window it was read in. With one-minute windows a line marked fifteen
seconds is read and sent every minute; one read every five minutes is in
every fifth report and skipped in the four between, and one read every
three hours travels eight times a day. So slow facts (antenna chains, a network's name, the
board's model) cost upload at their own pace, and every report is a whole
snapshot of what it carries: nothing is a difference from an earlier
report. An instance keeps its number, and counts in `NumberOfEntries`, in
the windows between its readings, and a collector keeps what it last had.

`bulkdata WiFi.Station.{mac}.Active present` reports whether each held
instance was seen this window. One that went is still reported, with
`Active` false and its key, until its number is given up, so a collector
keeps a client that left and its history, and knows it left.
`<Object>NumberOfEntries` counts the instances seen this window.

## 3. Writing a pack

The same static binary does all of it on a laptop:

```sh
reflex pack try templates/sta.tpl < samples/sta.txt   # parsed JSON, at once
reflex pack test packs/broadcom-wl         # every sample against its expected JSON, with a diff
reflex pack capture packs/broadcom-wl      # on a gateway: run the pack once, save its output
                                           # as samples, MACs and serials replaced
```

When a template does not fit, it says so against the template, not the
input: `sta.tpl line 7 ("smoothed rssi: {{ signal_dbm | int }}")
matched 0 of 5 records; closest input line: "smoothed rssi : -66"`.

Supporting a new chipset: `capture` on one gateway, write templates against
the samples, `test` until it passes, open a PR. CI runs every pack's samples
on every change to the engine, so no engine change breaks a pack silently.

## 4. Execution: restricted

Unchanged from what is built:

- A program runs without a shell, from an argument list, with an empty
  environment, stdin closed, at the lowest priority, under a timeout and an
  output cap.
- Substituted values (`${BSS}`) come from discovery and are checked against
  the discovery's pattern before use.
- Only the programs a pack names can run, and only reads: a pack is reviewed
  for that before it is accepted.
- A pack runs only from the directories reflex's configuration file
  names, or compiled into the binary. A collector cannot name one, and
  settings fetched from a collector can switch collection lines off and
  change their intervals, never add a line. Packs are not signed: a
  directory is trusted as the configuration file is.

## 5. Builds and size

Measured 2026-12-14, x86_64 release, current main (armv7 was about 25%
smaller when last measured):

| Build | Size |
| --- | --- |
| TLS, Broadcom collector | 1,717,528 B |
| TLS | 1,680,808 B |
| No TLS, Broadcom collector | 755,904 B |
| No TLS | 721,296 B |

TLS is about 960 KB, more than half the binary. The Broadcom collector is
about 35 KB; as a pack it would be a few KB of text.

**Builds**, per architecture, two independent switches:

| Build | TLS | USP Service | For |
| --- | --- | --- | --- |
| lean | no | no | TR-069 gateways reporting over the management network |
| usp | no | yes | USP gateways (the Broker socket is local; no TLS needed) |
| lean-tls | yes | no | TR-069 gateways that must encrypt on the gateway |
| usp-tls | yes | yes | USP gateways that also push over HTTPS |

Each can embed one pack (the binary can then run nothing else) or load
packs from files.

**How many, and their names.** A build is architecture, pack, TLS and USP:
`reflex-<version>-<arch>-<pack>[-tls][-usp]`. The plain name is the lean
build; `-tls` and `-usp` are added only when on. `generic` embeds no pack
and loads packs from files.

| File | Pack | TLS | USP |
| --- | --- | --- | --- |
| `reflex-0.2.0-armv7-broadcom-wl` | `broadcom-wl`, embedded | no | no |
| `reflex-0.2.0-armv7-broadcom-wl-tls` | `broadcom-wl`, embedded | yes | no |
| `reflex-0.2.0-armv7-broadcom-wl-usp` | `broadcom-wl`, embedded | no | yes |
| `reflex-0.2.0-armv7-broadcom-wl-tls-usp` | `broadcom-wl`, embedded | yes | yes |
| `reflex-0.2.0-aarch64-nl80211-usp` | `nl80211`, embedded | no | yes |
| `reflex-0.2.0-armv7-generic` | none; loads packs from files | no | no |
| `reflex-0.2.0-armv7-generic-tls-usp` | none; loads packs from files | yes | yes |
| `reflex-0.2.0-x86_64-generic-tls-usp` | none (lab harnesses) | yes | yes |

**Pack names** are the vendor spelled out and the tool the pack reads,
because a pack follows the driver, not the chip: a Broadcom chip on a
mainline Linux driver has no `wl` and is read with `iw`. Vendors are never
abbreviated (`mtk` reads as MikroTik, itself a gateway vendor).

| Pack | Covers |
| --- | --- |
| `broadcom-wl` | Broadcom's proprietary driver, through `wl` |
| `mediatek-<tool>` | MediaTek's proprietary driver; the tool is named once seen on a gateway |
| `nl80211` | any mainline Linux WiFi driver through `iw`: Broadcom, MediaTek, Qualcomm on OpenWrt and prplOS |

The full matrix is 4 variants (TLS and USP on or off) per pack per
architecture. With two architectures for gateways (armv7, aarch64), three packs (generic, broadcom-wl, nl80211) and x86_64 for labs, that is
2 × 3 × 4 + 4 = 28 binaries a release, each a few hundred kilobytes and each
built in CI anyway to check its size. Proposed: CI builds all of them and
enforces the budgets; a release publishes them all, since an unused binary
costs nothing but a line in the release notes, and an ISP picks the one
that fits its gateway.

**Ways to smaller, in order of effect:**

1. No TLS in the default gateway build: about -960 KB, measured.
2. No USP Service where the gateway has no USP: not measured, likely 100 KB
   or more.
3. Hand-written JSON instead of the JSON library: not measured, likely 50 to
   100 KB.
4. A template engine held to its own budget (below).

**Budgets, enforced in CI per PR, with the difference shown.** Set by the
owner on 2026-12-14 from measurements, after the first budgets (600 KB
lean, 50 KB engine) proved below what main already weighed:

| armv7 build | Measured 2026-12-14 | Budget |
| --- | --- | --- |
| lean, with the engine and a pack | 827 KB (`pack-broadcom-wl`) | 950 KB |
| any TLS build | about 1.75 MB (estimated) | 1.9 MB |
| the engine and the pack runner | 116 KB | 150 KB |

Measured on armv7 without TLS: main 705,580 B; with the engine and
runner 821,668 B; with the `broadcom-wl` pack compiled in 827,484 B (the
pack itself, 5.8 KB). Still to measure: the Thumb-2 target
(`thumbv7neon-unknown-linux-musleabihf`), whose 2-byte instructions usually
shrink a whole binary by a quarter, and rebuilding the standard library
with only what reflex uses.
