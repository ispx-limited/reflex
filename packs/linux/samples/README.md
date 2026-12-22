# linux samples

The kernel's files as a 4-core ARMv7 gateway with 1 GB of memory writes
them, trimmed to their first lines; `agent.txt` is `/proc/self/status` of
reflex itself. The figures are typical of such a gateway, not a capture. `netdev.txt`
is `/proc/net/dev` for a gateway with a WAN port, LAN ports and a bridge,
and `link.txt` one interface's `operstate`. `kernel.txt`, `cpu.txt`, `cpus.txt` and
`board.txt` are the kernel's version line, one core of `/proc/cpuinfo`,
the online range and a device-tree model, made up for an ARMv7 board.
