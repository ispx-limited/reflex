## wl -i <radio> chan_info: the channels the radio may use, and those of
## them it must watch for radar on.
Channel {{ radar_channels | int | join }} {{ _ }} Band, RADAR {{ _ | rest }}
Channel {{ channels | int | join }} {{ _ | rest }}
