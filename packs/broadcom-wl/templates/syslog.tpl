## /var/log/messages: hostapd's disassociations, counted per client.
## This firmware logs every deauthentication reason as UNKNOWN (0), so
## only the count is worth keeping.
<log name="disassociation">
{{ at }} {{ _ }} hostapd: {{ _ }} {{ iface }}: STA {{ mac | mac }} IEEE 802.11: disassociated
<count name="disassociations" by="mac"/>
</log>
