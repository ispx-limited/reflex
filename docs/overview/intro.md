# Introduction

reflex runs on a broadband gateway and answers the question a support call
starts with: is it the line, the gateway or the Wi-Fi?

It is for ISPs. The ISP installs it on its subscribers' gateways from the
ACS or USP Controller it already has, and the results go to the ISP.

## How it works

- **Probes** measure to the targets you choose, on their own intervals.
- **Packs** read the gateway: its own files, and the tools of its Wi-Fi
  chipset where it lends them.
- **A window**, five minutes unless you say otherwise, gathers both into one
  report. The last windows are kept in memory, so a collector that was away
  is sent what it missed.
- **Results leave** through the gateway's USP Broker, over HTTP, or both.

Every report also says where it was measured from. A container behind the
gateway's NAT and one on its WAN measure different things, and a latency
means little without knowing which.

## What it does not do

- It does not change the gateway. It reads, and reports.
- It does not look at what a subscriber does online: no traffic is
  captured, and no names of sites or devices are read.
- It does not judge. It reports values, and raises an event when a target
  passes a threshold you set. What to make of them is the collector's.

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
