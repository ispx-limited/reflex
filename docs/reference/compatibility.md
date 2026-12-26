# Compatibility

reflex has run on a production gateway from a major vendor, measuring the
line and reporting back. It was installed there as the vendor's own kind of
package.

It has also been tested on three open gateway systems, emulated:

| Gateway system | Tests the line | Sends pings | Back after a restart | Removes cleanly | Version |
|---|---|---|---|---|---|
| prplOS 5.2.1 | Yes | Not allowed | Yes | Yes | 0.8.0 |
| OpenWrt 24.10.8 | Yes | Not allowed | Yes | Yes | 0.8.0 |
| RDK-B 2026Q1 | Yes | Yes | Not tried | Yes | 0.8.0 |

Where pings are not allowed, the system does not let an installed app send
them. Every other test still works.

It used less than 2 MB of memory on each. In a home with a hundred Wi-Fi
devices, expect about 4.5 MB.

RDK-B does not take container images, only a package of its own kind, which
a release does not include. For the test one was made from the released
program.

The [script](../guides/script.md) has not been run on a gateway yet.

## Tell us about yours

Results from other gateways are welcome, by
[pull request](https://github.com/ispx-limited/reflex/blob/main/CONTRIBUTING.md).
Leave out serial numbers, addresses and the operator's name.

The full record of each test is in
[`compatibility.yaml`](https://github.com/ispx-limited/reflex/blob/main/compatibility.yaml),
which the [cpecontainers](https://github.com/cpecontainers/index) catalogue
also reads.
