## /proc/stat: CPU time across every core since boot, in clock ticks.
## A collector draws the counters as rates.
cpu {{ cpu_user | int }} {{ cpu_nice | int }} {{ cpu_system | int }} {{ cpu_idle | int }} {{ cpu_iowait | int }} {{ cpu_irq | int }} {{ cpu_softirq | int }} {{ _ | rest }}
