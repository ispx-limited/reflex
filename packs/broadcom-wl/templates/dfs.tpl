## wl -i <radio> dfs_status_all: radar detection state per sub-state.
<group name="dfs" key="sub">
@{{ sub | int }}: state: {{ state | phrase }}, time elapsed: {{ elapsed_ms | int }}ms, chanspec: {{ chanspec | phrase }}, chanspec last cleared: {{ cleared | phrase }}, sub type: {{ _ }}
</group>
