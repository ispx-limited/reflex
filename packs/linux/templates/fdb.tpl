## brctl showmacs <bridge>: every MAC the bridge has seen, the port it is
## behind and whether it is the gateway's own.
<table name="fdb" key="mac" header="port no">
{{ port | int }} {{ mac | mac | lower }} {{ local | word }} {{ age_s | number }}
</table>
