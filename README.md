<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/images/reflex-dark.png">
    <img alt="reflex" src="docs/assets/images/reflex-light.png" width="320">
  </picture>
</h1>

A quality-of-experience agent that an ISP installs on its subscribers'
broadband gateways. It measures the line from the gateway itself, reads
how the gateway and its Wi-Fi are doing, and reports to the ISP every few
minutes.

- **Probes:** latency, loss and jitter over ICMP, TCP and UDP (STAMP), DNS
  lookups and HTTP fetches, over IPv4 and IPv6. When a target degrades it
  can trace the path to it.
- **The gateway:** memory, CPU, interfaces and wired ports, and Broadcom
  radios with their Wi-Fi clients, through [packs](#packs). How much of
  this it can read depends on what the gateway lets it see.
- **Reports:** over USP, as objects of the gateway's own data model, or
  over HTTP to a collector, as TR-181 Bulk Data JSON. It needs no
  particular ACS.

## Ways to run it

In order of preference. Use the first one the gateway can do.

| | What runs | Use it when | Status |
|---|---|---|---|
| 1. [Container](#container) | An OCI image holding one static binary | The gateway has an execution environment that takes OCI images | Released |
| 2. [Binary](#binary) | The same binary, as a process of the firmware or in a vendor's own package | There is no such environment, or it takes another package format | Released, without a package or start script |
| 3. [Script](#script) | A shell script and the gateway's own tools, which only collect | Nothing can be built for the gateway's processor | Released, with no probes |

A container comes first because the gateway's software module management
installs, limits, restarts and removes it, and it is kept apart from the
firmware. The other two usually run as part of the firmware, as root.

### Container

An ISP installs the image from its ACS or USP Controller, through the
gateway's software module management: `Device.SoftwareModules.`, first
defined in TR-157 and now part of TR-181. USP calls it `InstallDU()` and
TR-069 calls it `ChangeDUState`. The image is
`ghcr.io/ispx-limited/reflex:<version>`, for armv7, arm64 and amd64.

These are the arguments an install on prplOS 5.2.1 needed:

```
Device.SoftwareModules.InstallDU(
  URL="docker://ghcr.io/ispx-limited/reflex:<version>-<amd64, arm64 or armv7>",
  UUID="<a version 5 UUID>",
  ExecutionEnvRef="generic",
  HostObject=[{Source="/var/run/usp", Destination="/run/usp", Options="type=mount,bind,create=dir"}],
  NetworkConfig={AccessInterfaces=[{Reference="Lan"},{Reference="Wan"}]},
  EnvVariable=[{Key="REFLEX_COLLECTOR_URL", Value="https://collector.isp.example/reports"},
               {Key="REFLEX_COLLECTOR_TOKEN", Value="<this gateway's credential>"}])
```

The container sees only what the install gives it, so ask for what you
want measured:

| Give it | For | Without it |
|---|---|---|
| A network that reaches the WAN | Every probe, and reports over HTTP | Targets fail and nothing is delivered, though the install looks healthy |
| The USP Broker's sockets | Settings, results and events over USP | Settings come from the install, a file or the collector, and results go over HTTP |
| A ping socket (`net.ipv4.ping_group_range`) or `CAP_NET_RAW` | ICMP targets | They report that they are not permitted, and the others measure |
| The gateway's own network, not one behind its NAT | Its interfaces, ports and bridges, and the line as it is | The container's own interface, and the line plus the gateway |
| The gateway's `/proc` | The gateway's CPU and memory | Whatever the container's `/proc` shows |
| `wl`, and `acs_cli2` for the other channels, with what they need to run | Wi-Fi radios, clients and channels | No Wi-Fi readings |

Every report says where it measured from: see
[Where it can measure](#where-it-can-measure).

As it comes, the image looks up one name through the resolver the gateway
gives it and reports nowhere. Set your own targets and collector in one of
these ways:

- **At install**, with environment variables:

  | Variable | Sets |
  |---|---|
  | `REFLEX_COLLECTOR_URL` | Where to report, and turns reporting on |
  | `REFLEX_COLLECTOR_TOKEN` | The token it reports with |
  | `REFLEX_SERIAL_NUMBER` | The gateway's serial number, for its reports |
  | `REFLEX_PACK` | The packs to collect with |
  | `REFLEX_SETTINGS` | Anything the configuration file can hold, as JSON |

  They are applied once and saved. A change made later, over USP or by the
  collector, is kept through a restart, and an install with different
  values takes effect.
- **From the collector**, once it is known: see
  [What the collector tells the agent](#what-the-collector-tells-the-agent).
- **Over USP**, with a Set. It applies without a restart and is kept
  across a reboot.
- **With a file**, `config.json`, mounted at `/etc/reflex` or built into
  an image of your own.

Some firmware drops the variables of a first install: OpenWrt 24.10.8 with
the iopsys stack does. Check the collector hears from the gateway.

### Binary

Each release carries a static binary per architecture that needs nothing
from the gateway but its kernel: about 1.4 MB for armv7 and 1.9 MB for
x86_64, TLS included. It is the same program as the image holds, which has
every pack compiled in.

What goes around it is yours to supply: a configuration file, something
that starts it after the WAN is up and restarts it, and the vendor's
package format where the gateway takes one. Stop it with SIGTERM, and it
sends the window it was in the middle of. For a gateway with no app
runtime at all, the cpecontainers guide to
[gateways with no app runtime](https://cpecontainers.io/guides/legacy/)
covers delivering and signing one.

Run as a process of the firmware, it sees the gateway's own network,
files and tools, so it can read more than most containers. That is also
why it comes second: nothing then keeps it apart from the firmware.

### Script

For a gateway that can run neither. [`script/reflex.sh`](script/reflex.sh)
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

```bash
docker run -p 8081:8081 ghcr.io/ispx-limited/reflex-receiver:<version> \
  --collector https://collector.isp.example/reports
```

It listens with plain HTTP, so put a TLS proxy in front of it. It remembers
each gateway's last report in memory, so run one, or send a gateway always
to the same one.

On the gateway, `sh reflex.sh CONFIG` with a file of plain lines:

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

## Try it

With Docker and no gateway:

```bash
docker run --rm ghcr.io/ispx-limited/reflex:<version> --once   # probe every target once, report, exit
docker run --rm ghcr.io/ispx-limited/reflex:<version> --caps   # what the agent can see from here
```

From source, `cargo run -- --config config.example.json --once`.

## Configuration

Configuration is a JSON file (`--config`, `REFLEX_CONFIG`, or
`/etc/reflex/config.json`), or [variables given at install](#container).
Its keys are the writable parameters of the
data model, [`Device.X_ISPX-CO_Reflex.`](docs/data-model.md), with the same
names, units, defaults and ranges, so a file and a USP Set say the same
thing:

```json
{
  "WindowSeconds": 300,
  "Target": [
    { "Alias": "bng", "Type": "ICMP", "Host": "192.0.2.1", "LossThreshold": 2 },
    { "Alias": "bng-v6", "Type": "ICMP", "Host": "2001:db8::1" },
    { "Alias": "gateway-ll", "Type": "ICMP", "Host": "fe80::1%br-lan" },
    { "Alias": "web", "Type": "TCP", "Host": "cdn.example", "Port": 443, "ProtocolVersion": "IPv6" },
    { "Alias": "resolver", "Type": "DNS", "QueryName": "example.com", "RecordType": "AAAA" },
    { "Alias": "stamp", "Type": "UDP", "Host": "stamp.isp.example" },
    { "Alias": "portal", "Type": "HTTP", "URL": "https://www.isp.example/" }
  ],
  "Collector": { "Enable": true, "URL": "http://[2001:db8::10]:8080/reports", "Token": "..." }
}
```

## Reports

Each window is one Bulk Data `Report` entry: `CollectionTime` plus every
known parameter of the model by its full path, for example
`Device.X_ISPX-CO_Reflex.Target.1.Result.P95RTT`. Round trips are in
microseconds. The collector's token is never reported.

The data model is [docs/reflex-1-0-0.xml](docs/reflex-1-0-0.xml), a BBF
data model document validated against TR-181 2.21 in CI; the readable
form, [docs/data-model.md](docs/data-model.md), is generated from it by
`scripts/dm-doc.py`.

### History and outages

The agent keeps its last `HistoryWindows` windows in memory, and no more
than 2 MB of them: a pack's readings ride in every window, so a home
with many Wi-Fi clients keeps fewer windows rather than outgrowing its
container. When the collector is unreachable it keeps them, and when the
collector returns it sends every window it missed, oldest first, several
to a POST in one Bulk Data `Report` array. Windows older than the
history are dropped, and `Collector.DroppedWindows` counts them. Nothing
is written to flash, so the history survives a collector outage but not
a gateway reboot.

## Packs

A pack turns a command's output or a log into data, from text files: a
recipe of what to run and how often, a template per command marking the
values in its output, and a list of where each record goes. Supporting a
new chipset or a new command is writing a pack, not a release. See
[`docs/packs.md`](docs/packs.md).

[`packs/broadcom-wl`](packs/broadcom-wl/) reads a Broadcom radio through
`wl`: channel use and interference, noise, temperature, antenna chains,
counters, each client's signal, rates and capabilities (the best MCS it
takes included), each network's security and whether it is up, the
channels a radio may use and must watch for radar on, how busy each
channel around it is and how many networks are on it, and which clients
are extenders on a backhaul network. `reflex pack test packs/broadcom-wl`
checks its templates against the captured samples in `samples/`.

It needs `wl` where the agent can run it, and collects nothing where there
is no Broadcom radio. There are two ways to use it:

- The image, and the release binary
  `reflex-armv7-unknown-linux-musleabihf-broadcom-wl`, have it compiled in.
- Any build reads a pack directory named in the configuration file, so the
  pack can change without a new binary:

  ```json
  { "Bootstrap": { "Pack": "linux,/etc/reflex/packs/broadcom-wl" } }
  ```

Only the configuration file and the install can name a pack, since a pack
runs programs.

Each line of a pack's recipe has its own interval, never shorter in
effect than the window, and a value is sent in the report for the window
it was read in: a client's signal every window, a radio's antenna chains
every fifth, a board's model a few times a day. A collector keeps the
last value it had for anything a report leaves out.

[`packs/linux`](packs/linux/) is compiled into every build: the
gateway's memory, CPU time, load and uptime from the kernel's own files,
every network interface's counters and link state (the wired ports and
the WAN), a wired port's speed and duplex, each bridge's forwarding
table (which client is behind which port), what the gateway is as far as
the kernel says (kernel version, processor, board model where there is
one), and the agent's own resident memory. A container that shares the
host's `/proc` reports the gateway's figures.

With no `Pack` in the configuration file, every pack compiled into the
build runs. Naming one replaces that list, so name `linux` too to keep it.
Several are comma separated, each a directory or the name of one compiled
in, `"Pack": "broadcom-wl,linux,/etc/reflex/packs/mine"`; they collect as
one and report as one `Pack`.

### What packs report about a home

The `linux` pack reports the MAC address of every device in a bridge's
forwarding table, where the agent can run `brctl`. The image has no
tools of its own, so from a container that is only where the gateway
lends one. The `broadcom-wl` pack reports each Wi-Fi client's MAC
address and the names of the gateway's own networks. Neighbouring
networks are counted, never named. That is personal data in most places:
send it over `https://` or a network you trust, and keep it no longer
than you need. No pack here reads host names or what a device connects
to.

## Where it can measure

At start the agent checks its default routes and gateways (IPv4 and
IPv6), addresses, resolver and which ICMP sockets it may open, and
reports them with every window. An execution environment that mounts no
`/etc/resolv.conf` gets the DNS forwarder on its own host where there is
one, else the default gateway, which runs the LAN's, as its resolver,
and names are then looked up directly, as they are when `Resolver` is
configured: the C library would spend its whole timeout failing first.
ICMP uses an unprivileged ping socket where `net.ipv4.ping_group_range`
allows, a raw socket where the environment grants `CAP_NET_RAW`, and
otherwise reports ICMP as unavailable while TCP and DNS keep measuring.

## USP

When a Broker's socket is present (`/var/run/usp/broker_controller_path`,
or `/run/usp/` as app environments mount it; `REFLEX_USP_SOCKET`
overrides), the agent registers `Device.X_ISPX-CO_Reflex.` with it and
serves Get, Set, Add and Delete of `Target` rows, GetInstances,
GetSupportedDM, the `ProbeNow()`, `HTTPTest()` and `PathTrace()` commands,
and the `Degraded!` and `Recovered!` events. `PathTrace()` needs no
privilege: it sends UDP probes with rising hop limits and reads the
routers' ICMP errors from the socket's error queue. With `AutoPathTrace`
on, a target that degrades is traced and the hops ride in its `Degraded!`
event.
A Set is validated like the configuration file, applied without a restart,
and written back to the file. Events and command results go to the
subscriptions the Broker places on the agent's
`Device.LocalAgent.Subscription.` table, so a Controller must subscribe to
`OperationComplete` on the object before it can call `ProbeNow()`, as
obuspa requires of any asynchronous command.

## Gateways without USP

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

### A collector on a private address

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

### A gateway whose firewall has to be asked

Some gateways keep an app behind the gateway's own firewall and lend it a
tool to ask for openings. `Bootstrap.FirewallCommand` names a command the
agent tells where it talks to, so the firewall is opened for those
destinations and no others:

```json
{ "Bootstrap": { "FirewallCommand": ["/usr/libexec/reflex-firewall"] } }
```

The command gets the whole list on its standard input, one destination a
line (`tcp ADDRESS PORT`, `udp ADDRESS PORT`, `icmp ADDRESS`,
`trace ADDRESS`), at start and whenever the list changes: a target added
or removed, a collector that moved, a name that resolves elsewhere. It
replaces what it opened before. A target reached by a name that moves
between addresses can lose a window's probes until the next list; targets
with fixed addresses do not. The command is the gateway package's; the
agent knows no vendor's tool.

### What the collector tells the agent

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

## Build

```bash
docker build --target binaries -o out .     # static musl binaries per architecture, and an armv7 build with the broadcom-wl pack compiled in
docker buildx build --platform linux/arm/v7,linux/arm64,linux/amd64 -t reflex .
```

## Releases

Each release publishes, from this repository's release workflow:

- Static binaries for armv7, aarch64 and x86_64, and one for armv7 with
  the `broadcom-wl` pack compiled in, with `SHA256SUMS`, on the GitHub
  release. Each carries a build provenance attestation:
  `gh attestation verify reflex-aarch64-unknown-linux-musl --repo ispx-limited/reflex`.
- An OCI image for the same three architectures at
  `ghcr.io/ispx-limited/reflex:<version>`, signed with cosign's keyless
  signing. The release's `image.txt` gives the digest:

  ```bash
  cosign verify ghcr.io/ispx-limited/reflex@sha256:<digest> \
    --certificate-identity-regexp '^https://github.com/ispx-limited/reflex/' \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com
  ```

Each architecture's image is also tagged by itself, `<version>-amd64`,
`<version>-arm64` and `<version>-armv7`, and signed. prplOS 5.2.1 cannot
pull the multi-architecture tag and needs one of these.
`images-by-architecture.txt` on the release lists them by digest.

For the [script](#script): `reflex.sh` and its recipes, attested as the
binaries are, and the receiver as `reflex-receiver` binaries and a signed
image, `ghcr.io/ispx-limited/reflex-receiver:<version>`, for arm64 and
amd64.

No gateway we know of checks these at install. They are for whoever
serves the package to the gateway to check first.

## Herder

[`herder/`](herder/) holds configuration for running reflex under
Herder, the ispx ACS, on USP gateways. reflex does not depend on it.

## Where it has run

`compatibility.yaml` holds one record per firmware build, and `app.yaml`
says what the agent needs from a gateway. Both are read by the
[cpecontainers](https://github.com/cpecontainers/index) catalogue, where
reflex is listed.

## Limitations

- The container has been proven on prplOS 5.2.1, emulated. ICMP was not
  permitted there. Results from other gateways are welcome.
- There is no package for any vendor's format.
- The script collects and does not probe, and has been run under busybox
  and not yet on a gateway.
- Wi-Fi is read from Broadcom radios with `wl` only. Any other radio
  needs a pack written for its tool.
- Packs only read. None starts a Wi-Fi scan or changes a setting. What is
  reported of other channels is the last survey Broadcom's channel daemon
  made, and nothing where the firmware does not lend an app `acs_cli2`.
- Over USP, a Get returns what packs read, but GetSupportedDM and
  GetInstances do not list those objects, so a Controller has to know the
  paths. They are in each pack's `outputs` file.
- A build without the default `tls` feature takes `http://` URLs only.
- The USP Service does not take search expressions in paths, and a Set is
  applied whole or not at all.
- History is held in memory only.
- Measures from wherever the execution environment attaches it: behind the
  gateway's NAT in most, on the WAN in some. The vantage in each report says
  which.
