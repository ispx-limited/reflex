# Changelog

## [0.9.1](https://github.com/ispx-limited/reflex/compare/v0.9.0...v0.9.1) (2027-01-01)


### Fixed

* **docs:** build the site for pull requests ([#34](https://github.com/ispx-limited/reflex/issues/34)) ([29f34f9](https://github.com/ispx-limited/reflex/commit/29f34f94e41a98fa9ee4eac1a2e86c16fa3aa0a7))
* **herder:** subscribe to each command by name and report the window's end ([#31](https://github.com/ispx-limited/reflex/issues/31)) ([f4acdfc](https://github.com/ispx-limited/reflex/commit/f4acdfc0413848bd431d779f486b2f4a8a5fdd6b))

## [0.9.0](https://github.com/ispx-limited/reflex/compare/v0.8.1...v0.9.0) (2026-12-27)


### Added

* **packs:** Wi-Fi from a Qualcomm radio on ath11k, read through iw ([#28](https://github.com/ispx-limited/reflex/issues/28)) ([5692faa](https://github.com/ispx-limited/reflex/commit/5692faa1e4d7354c87a36d779a7fcd346b8068ab))

## [0.8.1](https://github.com/ispx-limited/reflex/compare/v0.8.0...v0.8.1) (2026-12-26)


### Fixed

* **packs:** a container without /sys/devices is not reported as a failed collection ([#22](https://github.com/ispx-limited/reflex/issues/22)) ([b6d3ba5](https://github.com/ispx-limited/reflex/commit/b6d3ba5bfaf837315920bc8f030fffc92037ee79))
* **script:** the receiver's answer is one OpenWrt's web client accepts ([#24](https://github.com/ispx-limited/reflex/issues/24)) ([4bbb124](https://github.com/ispx-limited/reflex/commit/4bbb124b4e18de6c6190454cec6dedbc48b81df2))

## [0.8.0](https://github.com/ispx-limited/reflex/compare/v0.2.3...v0.8.0) (2026-12-26)


### Added

* a linux pack reports the gateway's CPU, memory, load and uptime and the agent's own memory, beside any other pack ([#14](https://github.com/ispx-limited/reflex/issues/14)) ([d8becd9](https://github.com/ispx-limited/reflex/commit/d8becd90f3dc01facaf184ea0c0afb640020c065))
* **install:** settings can be given as environment variables, and the image is safe to roll out as it comes ([#18](https://github.com/ispx-limited/reflex/issues/18)) ([b32fda8](https://github.com/ispx-limited/reflex/commit/b32fda8432286c8e3484558abe9483f35be0a981))
* packs report interfaces, the bridge table, port speed, network security and radio channels, and name packs compiled in ([#15](https://github.com/ispx-limited/reflex/issues/15)) ([170659b](https://github.com/ispx-limited/reflex/commit/170659be9c0da627ffa2f083b7db5bda4e9cf5f0))
* packs turn a gateway's command output into data, with a pack for Broadcom radios ([03e4b67](https://github.com/ispx-limited/reflex/commit/03e4b672f151f1fc5a29daf1e79eb0b8f1024e12))
* **packs:** broadcom-wl reports how busy each channel is and how many networks are on it ([#17](https://github.com/ispx-limited/reflex/issues/17)) ([f8afc9f](https://github.com/ispx-limited/reflex/commit/f8afc9fa070d61b45ed1c62c8bc43af7250bda38))
* **script:** a script for gateways that can run neither the container nor the binary, and a receiver that reads it ([#19](https://github.com/ispx-limited/reflex/issues/19)) ([5620d89](https://github.com/ispx-limited/reflex/commit/5620d89e69a8279ee050fcce612659391e1614bb))


### Documentation

* a documentation site, and a README that is a front page ([#20](https://github.com/ispx-limited/reflex/issues/20)) ([ecb6bec](https://github.com/ispx-limited/reflex/commit/ecb6becb5f30936d2f6513cd5863a084ef7eb5a6))

## [0.2.3](https://github.com/ispx-limited/reflex/compare/v0.2.2...v0.2.3) (2026-12-12)


### Fixed

* name the ICMP socket requirement as the catalogue's vocabulary does ([#10](https://github.com/ispx-limited/reflex/issues/10)) ([c58c3ed](https://github.com/ispx-limited/reflex/commit/c58c3edeb4514457a86a0c8b3877c067abf9a2ae))

## [0.2.2](https://github.com/ispx-limited/reflex/compare/v0.2.1...v0.2.2) (2026-12-12)


### Fixed

* the catalogue manifest names cpecontainers.io ([#8](https://github.com/ispx-limited/reflex/issues/8)) ([11d44cc](https://github.com/ispx-limited/reflex/commit/11d44cca132c6167b87d18638e1bd85010b014ba))

## [0.2.1](https://github.com/ispx-limited/reflex/compare/v0.2.0...v0.2.1) (2026-12-12)


### Fixed

* tag each architecture's image by itself, for pullers that cannot read an index ([#6](https://github.com/ispx-limited/reflex/issues/6)) ([b7f7fe2](https://github.com/ispx-limited/reflex/commit/b7f7fe20d1300fd3927490f10cce01faf2e8863d))

## [0.2.0](https://github.com/ispx-limited/reflex/compare/v0.1.0...v0.2.0) (2026-12-12)


### Added

* describe reflex for the broadbandhub catalogue ([#4](https://github.com/ispx-limited/reflex/issues/4)) ([c7e3430](https://github.com/ispx-limited/reflex/commit/c7e3430b0b891e4928a4333b7f9aa54264d28e87))

## 0.1.0 (2026-12-10)


### Added

* reflex, a quality-of-experience agent for broadband gateways ([99347c8](https://github.com/ispx-limited/reflex/commit/99347c80f3b9d437deec30bddb71571d4c5b903a))
