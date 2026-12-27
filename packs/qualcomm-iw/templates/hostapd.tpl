## /var/log/messages as OpenWrt's logd writes it: hostapd's
## disassociations, counted per client.
<log name="departure">
{{ _ }} {{ _ }} {{ _ }} {{ _ }} {{ _ }} {{ _ }} hostapd: {{ iface }}: STA {{ mac | mac }} IEEE 802.11: disassociated
<count name="departures" by="mac"/>
</log>
