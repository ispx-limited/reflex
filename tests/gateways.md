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

Run 2026-12-27, code 8fddb9c16090bf0c113ecc3ba5a5b18947e71102c36fbb0b449283c135357d92
