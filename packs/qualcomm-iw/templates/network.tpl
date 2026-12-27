## hostapd_cli -i <network> get_config: the network's EasyMesh role and
## its security. hostapd numbers the role 1 for a backhaul network, 2 for
## a fronthaul one and 3 for both, and prints the line only when it is
## one of them. Each role is read as the line after its number, whatever
## that line says, since a line with no value to take only marks a place.
##
## Nothing else is taken. The answer can hold a passphrase (passphrase=,
## multi_ap_backhaul_wpa_passphrase=), and no line here names one.
multi_ap=1
{{ role | set(Backhaul-BSS) }}
multi_ap=2
{{ role | set(Fronthaul-BSS) }}
multi_ap=3
{{ role | set(Fronthaul-BSS Backhaul-BSS) }}
key_mgmt={{ security | rest }}
