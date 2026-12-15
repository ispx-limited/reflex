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
