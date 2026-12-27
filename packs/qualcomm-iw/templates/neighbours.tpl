## iw dev <radio> scan dump: the networks the radio's last scan heard.
## Only the channel is kept: names and addresses are other people's. A
## 2.4 GHz network gives its channel in the DS Parameter set, any network
## from 802.11n on in its HT operation.
<group name="heard">
BSS {{ _ | mac }}(on {{ _ | rest }}
DS Parameter set: channel {{ channel | int }}
* primary channel: {{ channel | int }}
</group>
