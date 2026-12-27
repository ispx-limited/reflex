# Writing a pack

## 1. What it is

A small engine inside reflex that turns any command a gateway can run, or
any log it writes, into structured data, driven entirely by text files.
The idea is TextFSM's and TTP's; the constraint is reflex's: it runs inside
a gateway's container, where about 7 MB of disk and 14 MB of memory may be
all there is.

Supporting a new chipset, a new command or a new log line is writing a
**pack**: text, never code, never a reflex release.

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
a 2 MB log costs only its new lines. The template for a collection is the one named after its ID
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
  set, an antenna mask as a count), `channel` (a Broadcom chanspec in hex,
  `0x1804`, as its primary 20 MHz channel), `frequency` (a frequency in MHz
  as its channel number, `5180` as 36) and `join` (every match of a line that
  repeats within a record, as a list; a collector gets them comma
  separated) and `set(x)` (a fixed value in place of the matched text, a
  number when it reads as one). A scaled number is whole when scaling
  leaves it whole.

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
<count name="disassociations" by="mac"/>
```

Why typed placeholders and not regular expressions: a fixed set of
matchers is a few kilobytes of engine, where a regular-expression library is
hundreds; it is predictable in time on a slow CPU; and a template stays
readable by someone who has never written a regex.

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

`bulkdata` is reflex's report, TR-181 Bulk Data JSON. `json all` is
accepted and does nothing yet: it is kept for a consumer that takes the
records whole.

Two more forms cover a table that one field does not identify:

```
bulkdata WiFi.Scan.{RADIO/channel}.Name survey.RADIO/channel
bulkdata WiFi.Scan.{RADIO/channel}.Busy survey.obss+nocat
bulkdata WiFi.Scan.{RADIO/channel}.APCount count neighbour with record.neighbours_heard
```

Fields joined with `/` make one key, `wl0/36`, and fields joined with `+`
and `-` are added and taken away. `count BLOCK with block.field` is how
many of BLOCK's records have the instance's key. It is 0 where there are
none, and left out when the command gave no answer: the record named
after `with` is a line the command always prints.

Two more turn a driver's times into shares, for a tool that prints
milliseconds where another prints percentages:

```
bulkdata WiFi.Scan.{RADIO/channel}.Busy percent survey.busy_ms of survey.active_ms
bulkdata WiFi.Radio.{RADIO}.Busy share air.busy_ms-tx_ms of air.active_ms
```

`percent A of B` is A as a percentage of B, both of one record. `share A
of B` is for counters that only grow: how far A moved since the instance
was last read, as a percentage of how far B did. It is left out of an
instance's first reading, and of one where B did not move or either went
back, which is a gateway that restarted. Both give a whole number, or one
decimal place.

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

The same static binary does all of it, on a laptop or a gateway:

```sh
reflex pack try templates/sta.tpl < samples/sta.txt   # parsed JSON, at once
reflex pack test packs/broadcom-wl         # every sample against its expected JSON
reflex pack run packs/broadcom-wl          # collect once here and print the values
```

`test` prints what it wanted and what it got for a sample that differs,
and prints the records of a sample that has no expected JSON yet, to check
and save.

Supporting a new chipset: save each command's output from a gateway as
`samples/NAME.txt`, replacing every MAC address, serial number, host name
and network name, write templates against the samples, `test` until it
passes, open a PR. CI runs every pack's samples
on every change to the engine, so no engine change breaks a pack silently.

## 4. Execution: restricted

- A program runs without a shell, from an argument list, with an empty
  environment, stdin closed, at the lowest priority, under a timeout and an
  output cap.
- Substituted values (`${BSS}`) come from discovery and are checked against
  the discovery's pattern before use.
- Only the programs a pack names can run, and only reads: a pack is reviewed
  for that before it is accepted.
- A pack runs only from the directories reflex's configuration file
  names, or compiled into the binary. A collector cannot name one or
  change what one collects. Packs are not signed: a
  directory is trusted as the configuration file is.

## 5. Builds and size

`linux` is compiled into every build. A chipset pack is compiled in by a
cargo feature, `pack-broadcom-wl` or `pack-qualcomm-iw`, and any build can
load a pack from a directory. A release carries the plain binary for each
architecture and the armv7 one with `broadcom-wl` compiled in; the image
carries both chipset packs.

Packs that collect together keep their own variables. Two chipsets' packs
both have a `RADIO`, each found where its driver puts it, and on a gateway
with one chipset the other pack finds none and collects nothing.

| Release binary | Size, 2026-12-26 |
| --- | --- |
| armv7 | 1,412,628 B |
| armv7 with `broadcom-wl` | 1,424,260 B |
| aarch64 | 1,587,592 B |
| x86_64 | 1,884,072 B |

A chipset pack adds about 12 KB. TLS is the largest single part: a build
that never needs `https://` can leave it out with `--no-default-features`.
CI fails a binary over 3 MB.

A pack is named after the vendor, spelled out, and the tool it reads,
because it follows the driver and not the chip: a Broadcom radio on a
mainline Linux driver has no `wl`, and needs a different pack.
