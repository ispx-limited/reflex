# qualcomm-iw samples

Not captured from a gateway. These are the output of `iw` as the
[cpe-labs chipset harness](https://github.com/ispx-limited/cpe-labs/tree/main/harness/chipset)
prints it for a simulated home: the text of each line is the format
string in `iw` 6.9's source (the version OpenWrt 24.10 ships), and the
lines that appear are the ones the mainline ath11k driver and mac80211
fill. Every address is locally administered and belongs to no device,
and the network names are made up.

What they cannot show is what a radio's firmware does behind a field: a
counter it leaves at zero, or one it updates every few seconds. A
capture from a Qualcomm gateway on OpenWrt should replace them, taken
the way the broadcom-wl samples were.

- `survey.txt`, `air.txt` and `channels.txt` are one `iw dev phy1-ap0
  survey dump`, read by three templates.
- `info.txt` and `radio.txt` are one `iw dev phy1-ap0 info`, on an
  80 MHz channel; `radio-20.txt` is the 2.4 GHz radio's.
- `stations.txt` is five clients, one for each form a rate line takes:
  802.11n, 802.11ac and 802.11ax on a wide channel, and 802.11ax on
  20 MHz, where `iw` names no width.
- `neighbours.txt` is three 5 GHz neighbours, which give their channel
  in the HT operation element only; `neighbours-2g.txt` is two 2.4 GHz
  ones, which give it in the DS Parameter set as well.
- `hostapd.txt` is five lines of `/var/log/messages` in the format of
  OpenWrt's logd, three of them a client leaving.
