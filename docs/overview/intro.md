# Introduction

reflex runs on a broadband gateway and answers the question a support call
starts with: is it the line, the gateway or the Wi-Fi?

It is for ISPs. The ISP installs it on its subscribers' gateways from the
ACS or USP Controller it already has, and the results go to the ISP.

## How it works

- **It tests the line**, every few seconds, to the places you choose.
- **It reads the gateway**: how busy it is, what is plugged in, and its
  Wi-Fi where the gateway allows it.
- **Every five minutes it sends a summary**, or as often as you say. If your
  server is away, it keeps the last ones and sends them when it is back.
- **Results reach you** through the USP Controller you already have, or
  directly to a server of yours.

Every report also says where on the gateway it was measured from. An app
kept behind the gateway's own network and one directly on the line measure
different things, and a delay means little without knowing which.

## What it does not do

- It does not change the gateway. It reads, and reports.
- It does not look at what a subscriber does online. No traffic is
  captured, and no names of sites or devices are read.
- It does not judge. It reports what it measured, and tells you when a limit
  you set is passed.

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

[Compatibility](../reference/compatibility.md) says where it has been run.
