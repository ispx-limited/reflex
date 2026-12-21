## /proc/self/status: reflex's own memory, kB. Read by reflex, so self
## is the agent.
VmHWM: {{ agent_peak_kb | int }} kB
VmRSS: {{ agent_resident_kb | int }} kB
