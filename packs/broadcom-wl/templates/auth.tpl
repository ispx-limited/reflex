## wl -i <network> wpa_auth: the network's security, as the driver names
## it (WPA2-PSK SAE), after the bitmask.
{{ _ | hex }} {{ security | rest }}
