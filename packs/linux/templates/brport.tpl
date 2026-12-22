## /sys/class/net/<port>/brport/port_no: the port's number in its
## bridge, in hex, as the forwarding table names it.
{{ port_no | hex }}
