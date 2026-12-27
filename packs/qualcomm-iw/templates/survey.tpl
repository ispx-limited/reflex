## iw dev <radio> survey dump, every channel: what the radio's last scan
## measured while it was on each, in milliseconds. A channel the scan did
## not visit has its frequency and nothing else.
##
## The channel in use counts since the radio started, not over a scan, so
## its times say nothing of how busy it is now (air.tpl works that out).
## Its line gives the time listened a value that is not a number, which
## keeps the real one out and leaves the channel with no busy share here.
<group name="scanned">
Survey data from {{ phy }}-ap{{ _ | int }}
frequency: {{ channel | int | frequency }} MHz [{{ active_ms | set(in use) }} use]
frequency: {{ channel | int | frequency }} MHz
noise: {{ noise_dbm | int }} dBm
channel active time: {{ active_ms | int }} ms
channel busy time: {{ busy_ms | int }} ms
</group>
