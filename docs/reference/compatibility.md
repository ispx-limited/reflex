# Compatibility

Where reflex has been run, and what was seen. The records are in
[`compatibility.yaml`](https://github.com/ispx-limited/reflex/blob/main/compatibility.yaml),
one per firmware build, and are read by the
[cpecontainers](https://github.com/cpecontainers/index) catalogue.

| Firmware | How | reflex | Result |
|---|---|---|---|
| prplOS 5.2.1, x86-64, emulated | Container, by `InstallDU()` | 0.1.0 | Works, except ICMP |

On that build:

- It registers with the USP Broker, and a Set is kept across a reboot.
- DNS and TCP targets, and reports over HTTP, work once the install asks
  for the WAN.
- ICMP targets report that they are not permitted, since the container has
  no privileges.
- It was reporting again 59 seconds after a reboot, and left nothing behind
  when removed.
- It used 1.3 MB of memory, with no packs. With packs and a hundred Wi-Fi
  clients it has been measured at 4.4 MB, in an 8 MB container that was not
  a gateway.

The script has been run under busybox, not yet on a gateway.

Results from other gateways are welcome, by
[pull request](https://github.com/ispx-limited/reflex/blob/main/CONTRIBUTING.md).
Leave out serial numbers, addresses and the operator's name.
