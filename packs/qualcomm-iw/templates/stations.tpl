## iw dev <network> station dump: one block per associated client. The
## rate lines differ by 802.11 generation, and a 20 MHz rate names no
## width, so each has its own line. The word a `set` stands on is the one
## it replaces: MBit/s for the mode, the MCS label for a 20 MHz width.
<group name="client" key="mac">
Station {{ mac | mac }} (on {{ phy }}-ap{{ _ | int }})
inactive time: {{ idle_s | int | scale(0.001) }} ms
rx bytes: {{ rx_bytes | int }}
rx packets: {{ rx_packets | int }}
tx bytes: {{ tx_bytes | int }}
tx packets: {{ tx_packets | int }}
tx retries: {{ retries | int }}
tx failed: {{ tx_failures | int }}
signal: {{ signal_dbm | int }} {{ _ | rest }}
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(HE) }} {{ bandwidth_mhz | int }}MHz HE-MCS {{ mcs | int }} HE-NSS {{ nss | int }} {{ _ | rest }}
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(HE) }} {{ bandwidth_mhz | set(20) }} {{ mcs | int }} HE-NSS {{ nss | int }} {{ _ | rest }}
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(VHT) }} VHT-MCS {{ mcs | int }} {{ bandwidth_mhz | int }}MHz short GI VHT-NSS {{ nss | int }}
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(VHT) }} VHT-MCS {{ mcs | int }} {{ bandwidth_mhz | int }}MHz VHT-NSS {{ nss | int }}
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(VHT) }} {{ bandwidth_mhz | set(20) }} {{ mcs | int }} short GI VHT-NSS {{ nss | int }}
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(VHT) }} {{ bandwidth_mhz | set(20) }} {{ mcs | int }} VHT-NSS {{ nss | int }}
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(HT) }} MCS {{ mcs | int }} {{ bandwidth_mhz | int }}MHz short GI
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(HT) }} MCS {{ mcs | int }} {{ bandwidth_mhz | int }}MHz
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(HT) }} {{ bandwidth_mhz | set(20) }} {{ mcs | int }} short GI
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} {{ mode | set(HT) }} {{ bandwidth_mhz | set(20) }} {{ mcs | int }}
tx bitrate: {{ tx_rate_kbps | number | scale(1000) }} MBit/s
tx duration: {{ tx_us | int }} us
rx bitrate: {{ rx_rate_kbps | number | scale(1000) }} MBit/s {{ _ | rest }}
rx bitrate: {{ rx_rate_kbps | number | scale(1000) }} MBit/s
rx duration: {{ rx_us | int }} us
connected time: {{ connected_s | int }} seconds
current time: {{ now_us | int | scale(1000) }} ms
</group>
