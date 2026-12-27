## iw dev <network> info: the network's name, and its radio, which is the
## part of the interface's own name before -ap.
Interface {{ phy }}-ap{{ _ | int }}
ssid {{ ssid | rest }}
