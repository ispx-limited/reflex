## iw dev <radio> survey dump, the channel in use: how long the radio has
## been on it and how much of that the channel was busy, the radio was
## receiving and the radio was sending, in milliseconds since it started.
## The record opens on the channel marked in use, and a field keeps the
## first value it is given, so the channels listed after it change nothing.
<group name="air">
frequency: {{ mhz | int }} MHz [in use]
noise: {{ noise_dbm | int }} dBm
channel active time: {{ active_ms | int }} ms
channel busy time: {{ busy_ms | int }} ms
channel receive time: {{ rx_ms | int }} ms
channel transmit time: {{ tx_ms | int }} ms
</group>
