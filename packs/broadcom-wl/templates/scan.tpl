## acs_cli2 -i <radio> dump scanresults: the networks the channel daemon
## last heard. Only the channel is kept: names and addresses are other
## people's. The last line is there even when it heard none.
do_dump_scan_results ifname:{{ _ }} bss count is:{{ neighbours_heard | int }}
<group name="neighbour">
BSSID: {{ _ }} chanspec: {{ channel | hex | channel }}
</group>
