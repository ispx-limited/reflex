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
  radios with their Wi-Fi clients, through [packs](https://docs.reflex.ispx.co/guides/packs/). How much of
  this it can read depends on what the gateway lets it see.
- **Reports:** over USP, as objects of the gateway's own data model, or
  over HTTP to a collector, as TR-181 Bulk Data JSON. It needs no
  particular ACS.

**Documentation: [docs.reflex.ispx.co](https://docs.reflex.ispx.co/)**

## Ways to run it

In order of preference. Use the first one the gateway can do.

| | What runs | Use it when |
|---|---|---|
| 1. [Container](https://docs.reflex.ispx.co/guides/container/) | An OCI image holding one static binary, installed through the gateway's software module management (TR-157, TR-181) | The gateway has an execution environment that takes OCI images |
| 2. [Binary](https://docs.reflex.ispx.co/guides/binary/) | The same program, as a process of the firmware or in a vendor's own package | There is no such environment, or it takes another package format |
| 3. [Script](https://docs.reflex.ispx.co/guides/script/) | A shell script and the gateway's own tools, which collect and do not probe | Nothing can be built for the gateway's processor |

The container comes first because the gateway installs, limits, restarts
and removes it, and it is kept apart from the firmware.

## Try it

With Docker and no gateway:

```bash
docker run --rm ghcr.io/ispx-limited/reflex:<version> --once   # probe once, report, exit
docker run --rm ghcr.io/ispx-limited/reflex:<version> --caps   # what it can see from here
```

The [quickstart](https://docs.reflex.ispx.co/guides/quickstart/) sends the reports somewhere.

## Limitations

- The container has been proven on prplOS 5.2.1, emulated, and the script
  under busybox. [What was seen](https://docs.reflex.ispx.co/reference/compatibility/).
- Wi-Fi is read from Broadcom radios only. Any other needs
  [a pack](https://docs.reflex.ispx.co/packs/) written for its tool.
- There is no package for any vendor's own format.
- History is kept in memory, and does not survive a reboot.

[The rest](https://docs.reflex.ispx.co/overview/intro/#limitations).

## Build

```bash
scripts/bootstrap.sh                        # check the toolchain, then lint and test
docker build --target binaries -o out .     # static binaries for every architecture
```

[CONTRIBUTING.md](CONTRIBUTING.md) says what is welcome and what CI checks.
`herder/` is configuration for running reflex under Herder, the ispx ACS;
reflex does not depend on it.
