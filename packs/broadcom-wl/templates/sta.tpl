## wl -i <if> sta_info all: one block per associated client.
<group name="station" key="mac">
[VER {{ _ }}] STA {{ mac | mac }}:
chanspec {{ chanspec }} ({{ _ }})
idle {{ idle_s | int }} seconds
in network {{ connected_s | int }} seconds
auth: {{ auth }}
flags {{ _ }}: {{ caps | rest }}
tx total pkts: {{ tx_packets | int }}
tx total bytes: {{ tx_bytes | int }}
tx failures: {{ tx_failures | int }}
rx data pkts: {{ rx_packets | int }}
rx data bytes: {{ rx_bytes | int }}
rate of last tx pkt: {{ tx_rate_kbps | int }} kbps - {{ _ }} kbps
rate of last rx pkt: {{ rx_rate_kbps | int }} kbps
per antenna average rssi of rx data frames: {{ rssi_per_antenna | rest }}
per antenna noise floor: {{ noise_dbm | int }} {{ _ | rest }}
tx pkts retries: {{ retries | int }}
tx pkts retry exhausted: {{ retries_exhausted | int }}
rx total pkts retried: {{ rx_retried | int }}
NSS{{ _ | int }} Tx: 0-{{ max_mcs | int | join }} {{ _ | rest }}
smoothed rssi: {{ signal_dbm | int }}
tx nrate
{{ mode | upper }} mcs {{ mcs | int }} Nss {{ nss | int }} {{ _ | rest }}
{{ mode | set(HT) }} index {{ mcs | int }} stf mode {{ _ }} {{ _ | rest }}
VENDOR OUI VALUE[{{ _ }}] {{ vendor_ouis | join }}
link bandwidth = {{ bandwidth_mhz | int }} MHZ
Max Rate = {{ max_rate_mbps | int }} Mbps
Frequency Bands Supported: {{ bands | rest }}
</group>
