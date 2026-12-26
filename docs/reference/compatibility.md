# Compatibility

reflex has run on a production gateway from a major vendor, measuring the
line and reporting back. It was installed there as the vendor's own kind of
package.

Before every release it also goes through three open gateway systems,
emulated, and a release is not made until each check has a result on each:

| | prplOS 5.2.1 | OpenWrt 24.10.8 | RDK-B 2026Q1 |
|---|---|---|---|
| Installs and takes its settings | Yes | Yes | Yes |
| Tests the line | Yes | Yes | Yes |
| Sends pings | Not allowed | Yes | Yes |
| Answers the gateway's USP agent | Yes | Yes | Yes |
| Comes back after a restart | Yes | Yes | When the ACS starts it |
| Removes cleanly | Yes | Yes | Yes |
| The script runs, and stops | Yes | Yes | Yes |

- **prplOS** does not let an installed app send pings. Every other test
  still works.
- **RDK-B** leaves every installed app stopped after a restart. Have the ACS
  start reflex again when the gateway comes back:
  [how](../guides/container.md#rdk-b).
- **RDK-B** takes a package of its own kind and not a container image. A
  release does not include one, and the test makes it from the released
  program.
- **OpenWrt** has no way to install apps as it ships. This is OpenWrt with
  the iopsys additions, as [cpe-labs](https://github.com/ispx-limited/cpe-labs)
  builds it, which also lets an app send pings.

It used less than 2 MB of memory on each. In a home with a hundred Wi-Fi
devices, expect about 4.5 MB.

## Tell us about yours

Results from other gateways are welcome, by
[pull request](https://github.com/ispx-limited/reflex/blob/main/CONTRIBUTING.md).
Leave out serial numbers, addresses and the operator's name.

The full record of each test is in
[`compatibility.yaml`](https://github.com/ispx-limited/reflex/blob/main/compatibility.yaml),
which the [cpecontainers](https://github.com/cpecontainers/index) catalogue
also reads.
