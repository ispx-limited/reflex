## /proc/loadavg: the gateway's load over 1, 5 and 15 minutes.
{{ load_1 | number }} {{ load_5 | number }} {{ load_15 | number }} {{ _ | rest }}
