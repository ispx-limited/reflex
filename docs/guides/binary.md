# Binary

For a gateway with no execution environment that takes OCI images, or one
that takes another package format.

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

## A gateway whose firewall has to be asked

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
