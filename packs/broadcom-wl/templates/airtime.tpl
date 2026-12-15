## wl -i <radio> bs_data: per-client share of the air since the last read.
<table name="airtime" key="mac" header="Station Address">
{{ mac | mac }} {{ phy_mbps | number }} {{ data_mbps | number }} {{ air_use | percent }} {{ data_use | percent }} {{ retries | percent }} {{ _ | rest }}
</table>
