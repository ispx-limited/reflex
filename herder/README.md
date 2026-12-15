# Herder integration

Config for running reflex under Herder, the ispx ACS, on USP gateways.
Each file is a Herder config document; upload them through
`POST /api/v1/config/entries` or keep them in a config source.

- `mapping.yaml`: the `reflex-tr181` mapping table, aliasing the agent's
  values into `canonical.reflex.*`, one entry per value for every
  target. List it in the TR-181 mapping profiles the gateways bind to.
- `module.yaml`: the `reflex` service module: two panels about the agent
  and one card per target with its figures, a round trip chart and lost
  probes. Its header says what to change on a gateway where reflex only
  reports.
- `wifi-module.yaml`: the `reflex-wifi` service module, for builds with
  a pack: a card per radio and per client, clients named from the
  gateway's host table (`Device.Hosts.Host`, through the mapping's
  `canonical.hosts.host.*`), traffic and retries drawn per second, and
  clients that left folded away with their history.
- `device-profile.yaml`: one reflex entry with a Probes and a WiFi tab,
  an overlay scoped to `tag:app:reflex`.
- `telemetry.yaml`: results sampled once a window through the gateway's
  Bulk Data agent, `Degraded!` and `Recovered!` on the device timeline,
  the `OperationComplete` subscription `ProbeNow()` needs, and
  ValueChange on the configuration the tab shows.

Needs Herder 0.107 or later: the WiFi module uses fields filled from
another collection, presence, per-collection cards, tabs and rates.
