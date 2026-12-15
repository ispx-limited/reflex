## wl -i <radio> counters: the driver's counters since the radio last reset.
reinit {{ _ }} reset {{ resets | int }} {{ _ | rest }}
txframe {{ tx_frames | int }} txbyte {{ tx_bytes | int }} txretrans {{ tx_retrans | int }} txlost {{ _ }} txfail {{ tx_fail | int }} {{ _ | rest }}
rxframe {{ rx_frames | int }} rxbyte {{ rx_bytes | int }} rxerror {{ rx_errors | int }}
txserr {{ _ }} txphyerr {{ _ }} txphycrs {{ _ }} txerror {{ tx_errors | int }} {{ _ | rest }}
rxdropped {{ _ }} rxcrc {{ rx_crc | int }} {{ _ | rest }}
txassocreq {{ _ }} txreassocreq {{ _ }} txdisassoc {{ tx_disassoc | int }} {{ _ | rest }}
txauth {{ _ }} txdeauth {{ tx_deauth | int }} {{ _ | rest }}
rxassocreq {{ _ }} rxreassocreq {{ _ }} rxdisassoc {{ rx_disassoc | int }} {{ _ | rest }}
rxauth {{ _ }} rxauth_req_ignored {{ _ }} rxauth_req_denied {{ _ }} rxdeauth {{ rx_deauth | int }} {{ _ | rest }}
txper_ucastdt {{ tx_per | percent }} txper_rts {{ _ }}
