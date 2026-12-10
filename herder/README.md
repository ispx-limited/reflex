# Herder integration

Config for running reflex under Herder, the ispx ACS, on USP gateways.
Each file is a Herder config document; upload them through
`POST /api/v1/config/entries` or keep them in a config source.

- `mapping.yaml`: the `reflex-tr181` mapping table, aliasing the first
  eight Target rows into `canonical.reflex.*`. List it in the TR-181
  mapping profiles the gateways bind to.
- `module.yaml`: the `reflex` service module, one card per target.
- `device-profile.yaml`: the tab, an overlay scoped to `tag:app:reflex`.
- `telemetry.yaml`: results sampled once a window through the gateway's
  Bulk Data agent, `Degraded!` and `Recovered!` on the device timeline,
  the `OperationComplete` subscription `ProbeNow()` needs, and
  ValueChange on the configuration the tab shows.

Needs Herder 0.99 or later, for the `timeline` subscription option and
overlay device profiles.
