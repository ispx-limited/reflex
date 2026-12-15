## /proc/meminfo: the gateway's memory, kB.
MemTotal: {{ mem_total_kb | int }} kB
MemFree: {{ mem_free_kb | int }} kB
MemAvailable: {{ mem_available_kb | int }} kB
