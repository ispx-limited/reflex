# broadcom-wl samples

Output of `wl` 17.10, `acs_cli2` and the syslog from a gateway,
captured on 2026-12-14. Every MAC address is replaced with a locally
administered `02:00:00:00:00:NN`, and host names and serials removed.

Edited beyond that, to exercise the templates, and marked as such:

- `sta.txt`: the second and third stations are cut down to the lines that
  matter. The third station's `rx nrate` is changed to an EHT rate, so a
  template that takes the transmit rate from the line after `tx nrate`
  is tested against an HT transmit rate followed by an EHT receive rate.
- `airtime.txt`: the captured table read 0.0 in every column. The second
  and third rows carry made-up figures so that numbers and percentages are
  parsed; the first row and the overall line are as captured.
- `chanim.txt` is the cpecontainers app-sample-wifi sample of the same
  driver version.
- `sta.txt`: the `VENDOR OUI VALUE` lines of the first two stations are
  copied from clients of another capture, which printed them.
- `counters.txt` is cut after the receive error lines; `rxchain.txt` is
  the 2.4 GHz radio's answer, `txchain.txt` the 5 GHz radio's.
- `map.txt` is the backhaul network's answer; `ssid.txt` has its name
  replaced.
- `sta-backhaul.txt` is an extender as the gateway's backhaul network
  (`wl0.2`, `0x2: Backhaul-BSS`) lists it, from a second
  gateway, MAC replaced. Its flags carry `DWDS_ACTIVE MAP`.
- `sta-ht.txt` is an 802.11n client (its rate is written `mcs index 15`),
  from the same gateway, MAC replaced. The capture's first line read
  `data[VER 8]`, leftover terminal output; the sample starts `[VER 8]`.

## Queues and the channel daemon's survey

Captured on 2026-12-22 from a second production gateway on `wl` 17.10.369,
every MAC, BSSID and SSID replaced (`02:00:00:00:00:NN` for clients,
`02:00:00:00:01:NN` and `NEIGHBOUR-NN` for neighbours).

- `pktq.txt`: `wl -i wl1 pktq_stats a:MAC` and `n:MAC` for two clients,
  then `wl -i wl1 pktq_stats` (the common queue). The figures are for the
  time since the previous read of the same queue: the first read only
  starts the count, and a client with no traffic in between prints the
  header alone. The second client's AMPDU queue carried traffic.
- `scan.txt`: `acs_cli2 -i wl1 dump scanresults`, the neighbours the
  channel daemon last heard, each with its chanspec and signal.
- `scanbss.txt`: `acs_cli2 -i wl1 dump bss`, neighbours per channel by how
  they overlap it. The header names six columns and each row prints
  seven, as captured.
- `candidate.txt`: `acs_cli2 -i wl1 dump candidate`, the daemon's score of
  each channel. Cut to the three channels it judged valid and one it ruled
  out for overlap; the others read the same as that one.
- `acschanim.txt`: `acs_cli2 -i wl1 dump chanim`, airtime and noise for
  every channel of the band, not only the one in use.

`wl scanresults` answers `Not Found` on this firmware; the daemon's dump is
the scan.
