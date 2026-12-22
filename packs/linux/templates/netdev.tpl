## /proc/net/dev: each interface's counters since it came up. A collector
## draws them as rates.
<table name="interface" key="ifname" header="face |bytes">
{{ ifname | word }}: {{ rx_bytes | int }} {{ rx_packets | int }} {{ rx_errors | int }} {{ rx_dropped | int }} {{ _ }} {{ _ }} {{ _ }} {{ _ }} {{ tx_bytes | int }} {{ tx_packets | int }} {{ tx_errors | int }} {{ tx_dropped | int }} {{ _ | rest }}
</table>
