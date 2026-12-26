# Container

The preferred way to run reflex. The gateway's software module management
installs, limits, restarts and removes it, and it is kept apart from the
firmware.

## Install it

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

## What to give it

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

## Settings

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
  [What the collector tells the agent](collector.md#what-the-collector-tells-the-agent).
- **Over USP**, with a Set. It applies without a restart and is kept
  across a reboot.
- **With a file**, `config.json`, mounted at `/etc/reflex` or built into
  an image of your own.

Some firmware drops the variables of a first install: OpenWrt 24.10.8 with
the iopsys stack does. Check the collector hears from the gateway.

## RDK-B

RDK-B installs a package of its own kind over HTTP, a tar of an unpacked
container, and not an image from a registry. The cpecontainers
[app template](https://github.com/cpecontainers/app-template) has a script
that makes one from the released arm64 binary.

It does not start installed apps again after a restart. Have the ACS do it
when it sees the gateway boot:

```
Device.SoftwareModules.ExecutionUnit.<n>.SetRequestedState(RequestedState=Active)
```

## Where it measures from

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
