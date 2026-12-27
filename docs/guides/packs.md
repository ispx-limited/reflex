# Reading the gateway and its Wi-Fi

A pack turns a command's output or a log into data, from text files: a
recipe of what to run and how often, a template per command marking the
values in its output, and a list of where each record goes. Supporting a
new chipset or a new command is writing a pack, not a release. See
[`docs/packs.md`](../packs.md).

[`packs/broadcom-wl`](https://github.com/ispx-limited/reflex/tree/main/packs/broadcom-wl) reads a Broadcom radio through
`wl`: channel use and interference, noise, temperature, antenna chains,
counters, each client's signal, rates and capabilities (the best MCS it
takes included), each network's security and whether it is up, the
channels a radio may use and must watch for radar on, how busy each
channel around it is and how many networks are on it, and which clients
are extenders on a backhaul network. `reflex pack test packs/broadcom-wl`
checks its templates against the captured samples in `samples/`.

It needs `wl` where the agent can run it, and collects nothing where there
is no Broadcom radio. There are two ways to use it:

- The image, and the release binary
  `reflex-armv7-unknown-linux-musleabihf-broadcom-wl`, have it compiled in.
- Any build reads a pack directory named in the configuration file, so the
  pack can change without a new binary:

  ```json
  { "Bootstrap": { "Pack": "linux,/etc/reflex/packs/broadcom-wl" } }
  ```

Only the configuration file and the install can name a pack, since a pack
runs programs.

Each line of a pack's recipe has its own interval, never shorter in
effect than the window, and a value is sent in the report for the window
it was read in: a client's signal every window, a radio's antenna chains
every fifth, a board's model a few times a day. A collector keeps the
last value it had for anything a report leaves out.

[`packs/qualcomm-iw`](https://github.com/ispx-limited/reflex/tree/main/packs/qualcomm-iw) reads a Qualcomm radio on the
mainline ath11k driver through `iw`, with the interface names OpenWrt
gives (`phy0-ap0`): how busy the channel is and how much of that is the
radio's own sending and what is not Wi-Fi, noise, the channel and its
width, each client's signal, rates, MCS, streams, counters and share of
the air, and for every channel the last scan visited how busy it was and
how many networks are on it. The image has it compiled in, and any build
reads it from a directory, as above.

Where the firmware lends an app `hostapd_cli`, it also reports each
network's security and whether it is for clients or for an extender.
hostapd's answer to that includes a network's passphrase when WPS is
configured; the pack keeps the two lines it names, and nothing of the
answer is stored, logged or reported.

It reports less than `broadcom-wl`, because `iw` says less. The driver
counts one receive time for every network's frames, so busy airtime is
not split into the radio's own networks and others'. Temperature, antenna
chains and radar state are not in what `iw` prints for an interface.

It has not been run on a gateway. Its templates are written from `iw`'s
source and the fields ath11k fills, and tested against the
[cpe-labs chipset harness](https://github.com/ispx-limited/cpe-labs/tree/main/harness/chipset),
which prints the same. Expect to adjust it against the first real radio.

[`packs/linux`](https://github.com/ispx-limited/reflex/tree/main/packs/linux) is compiled into every build: the
gateway's memory, CPU time, load and uptime from the kernel's own files,
every network interface's counters and link state (the wired ports and
the WAN), a wired port's speed and duplex, each bridge's forwarding
table (which client is behind which port), what the gateway is as far as
the kernel says (kernel version, processor, board model where there is
one), and the agent's own resident memory. A container that shares the
host's `/proc` reports the gateway's figures.

With no `Pack` in the configuration file, every pack compiled into the
build runs. Naming one replaces that list, so name `linux` too to keep it.
Several are comma separated, each a directory or the name of one compiled
in, `"Pack": "broadcom-wl,linux,/etc/reflex/packs/mine"`; they collect as
one and report as one `Pack`.

## What packs report about a home

The `linux` pack reports the MAC address of every device in a bridge's
forwarding table, where the agent can run `brctl`. The image has no
tools of its own, so from a container that is only where the gateway
lends one. The `broadcom-wl` and `qualcomm-iw` packs report each Wi-Fi
client's MAC address and the names of the gateway's own networks. Neighbouring
networks are counted, never named. That is personal data in most places:
send it over `https://` or a network you trust, and keep it no longer
than you need. No pack here reads host names or what a device connects
to.
