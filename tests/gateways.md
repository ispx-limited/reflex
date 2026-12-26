# What reflex did on each gateway

Written by `tests/gateways.py`, not by hand.

| Check | prplos | openwrt | rdkb |
|---|---|---|---|
| install | pass | pass | pass |
| settings | pass | pass | pass |
| line | pass | pass | pass |
| pings | not on this gateway: an unprivileged container may not | pass | pass |
| usp | pass | pass | pass |
| restart | pass | pass | not on this gateway: it starts no app after a restart; reflex runs again when its ACS starts it |
| remove | pass | pass | pass |
| script | pass | pass | pass |
| script stops | pass | pass | pass |

Run 2026-12-26, code adc0fc925cfc68c08df7bec2dde3d21f8edbbf5eb36895cf1ee50236ae2ea0a5
