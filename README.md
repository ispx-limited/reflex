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

It answers the question a support call starts with: is it the line, the
gateway or the Wi-Fi?

- **The line:** how fast and how reliably the gateway reaches the places you
  choose, and where on the way it slows down.
- **The gateway:** how busy it is, and what is plugged into it.
- **The Wi-Fi:** how crowded the channels are and how well each device is
  connected, on gateways with Broadcom Wi-Fi.

It works with the ACS or USP Controller you have, or with none.

**Documentation: [docs.reflex.ispx.co](https://docs.reflex.ispx.co/)**

## Ways to run it

In order of preference. Use the first one the gateway can do.

| | What runs | Use it when |
|---|---|---|
| 1. [Container](https://docs.reflex.ispx.co/guides/container/) | An app the ACS installs on the gateway, kept apart from its firmware | The gateway can run containers |
| 2. [Binary](https://docs.reflex.ispx.co/guides/binary/) | The same program, built into the firmware or a vendor's own package | It cannot, or it takes only the vendor's format |
| 3. [Script](https://docs.reflex.ispx.co/guides/script/) | A small script that reads the gateway and its Wi-Fi, and does not test the line | Neither will run on it |

The container comes first because the gateway installs, limits, restarts
and removes it for you.

## Try it

With Docker and no gateway:

```bash
docker run --rm ghcr.io/ispx-limited/reflex:<version> --once   # probe once, report, exit
docker run --rm ghcr.io/ispx-limited/reflex:<version> --caps   # what it can see from here
```

The [quickstart](https://docs.reflex.ispx.co/guides/quickstart/) sends the reports somewhere.

## Limitations

- **Wi-Fi details need a Broadcom gateway.** There is a pack for Qualcomm
  radios on OpenWrt's ath11k driver that has not been run on a gateway
  yet. On other chipsets, reflex reports on the line and the gateway but
  not the Wi-Fi.
- **What it can see depends on the gateway.** Some firmware does not let an
  installed app send pings, or read the Wi-Fi.
- **It observes and does not fix.** It never changes a setting or starts a
  Wi-Fi scan, so nearby networks are as current as the gateway's own last
  scan.
- **The script does not test the line.** It reads the gateway and its Wi-Fi
  only.
- **A restart clears unsent results.** They are kept in memory, so results
  waiting for a collector are lost if the gateway restarts.
- **Some gateways need a package of their own.** None is supplied for any
  vendor's format.

[Where it has been run](https://docs.reflex.ispx.co/reference/compatibility/).

## Build

```bash
scripts/bootstrap.sh                        # check the toolchain, then lint and test
docker build --target binaries -o out .     # static binaries for every architecture
```

[CONTRIBUTING.md](CONTRIBUTING.md) says what is welcome and what CI checks.
`herder/` is configuration for running reflex under Herder, the ispx ACS;
reflex does not depend on it.
