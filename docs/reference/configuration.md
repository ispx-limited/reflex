# Configuration

## The file

A JSON file, `/etc/reflex/config.json` unless `--config` or
`REFLEX_CONFIG` names another. Its keys are the writable parameters of the data model,
[`Device.X_ISPX-CO_Reflex.`](../data-model.md), with the same names, units,
defaults and ranges, so a file and a USP Set say the same thing:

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

Everything has a default, so a file holds only what you change. The
[data model](../data-model.md) lists every key with its range and default.

A file reflex cannot read, or a value out of range, stops it at start with
the reason. The file is written back when a Controller or the collector
changes something.

### Bootstrap

`Bootstrap` holds what a Controller or a collector must not be able to
change. It is not in the data model.

| Key | What it is |
|---|---|
| `SerialNumber` | The gateway's serial number, reported as `Identity.SerialNumber` |
| `Pack` | The [packs](../guides/packs.md) to collect with, comma separated, in place of the build's own |
| `CollectorCA` | A CA to trust for [the collector](../guides/collector.md#a-collector-on-a-private-address), as PEM, in place of the public ones |
| `CollectorURLCommand` | A command that prints [the collector's URL](../guides/collector.md#finding-the-collector) |
| `FirewallCommand` | A command told [where reflex connects to](../guides/binary.md#a-gateway-whose-firewall-has-to-be-asked) |

## Environment variables

| Variable | Sets |
|---|---|
| `REFLEX_COLLECTOR_URL` | Where to report, and turns reporting on |
| `REFLEX_COLLECTOR_TOKEN` | The token it reports with |
| `REFLEX_SERIAL_NUMBER` | The gateway's serial number, for its reports |
| `REFLEX_PACK` | The packs to collect with |
| `REFLEX_SETTINGS` | Anything the configuration file can hold, as JSON |

These are the installer's, and can set anything the file can. They are laid
over the file once and saved. A later change is kept through a restart, and
different values take effect at the next start.

| Variable | What it is |
|---|---|
| `REFLEX_CONFIG` | Where the file is |
| `REFLEX_USP_SOCKET` | The USP Broker's socket, when it is not in `/var/run/usp` or `/run/usp` |

## Who can change what

| | The file and the install | A USP Controller | The collector |
|---|---|---|---|
| Targets, window, history, resolver | Yes | Yes | Yes |
| Where to report | Yes | Yes | No |
| `Bootstrap` | Yes | No | No |

## Command line

| Command | What it does |
|---|---|
| `reflex` | Runs |
| `reflex --config PATH` | Runs with another file |
| `reflex --once` | Probes every target once, prints a report and exits |
| `reflex --caps` | Prints what it can see from here: addresses, resolver, ICMP, Broker |
| `reflex --version` | Prints the version |
| `reflex pack try`, `pack test`, `pack run` | [Writing a pack](../packs.md) |
| `reflex receive` | The [script's receiver](../guides/script.md), in the `reflex-receiver` builds only |
