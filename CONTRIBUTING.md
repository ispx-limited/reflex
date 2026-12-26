# Contributing

Bug reports, fixes and results from gateways reflex has not run on are
all welcome. For anything larger than a fix, open an issue first so the
approach can be agreed before the work is done.

## Build and test

`scripts/bootstrap.sh` checks the toolchain and runs everything below.

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
docker build --target binaries -o out .   # static binaries per architecture
```

CI also fails a binary over 3 MB. The agent runs in a few megabytes of
memory and disk on some gateways, so a new dependency, thread or buffer
needs its cost stated in the pull request: binary size and resident
memory before and after.

Before a release, `tests/gateways.py` runs it on emulated prplOS, OpenWrt and
RDK-B: installed, measuring, restarted and removed, and the script beside it.
Every check needs a result on every gateway, and the release is refused
until `tests/gateways.md` is for the code being released.

## The data model comes first

`docs/reflex-1-0-0.xml` is the contract. Configuration keys, report
names and USP paths all come from it, so a change to any of them starts
in the XML. Then regenerate what is derived from it:

```bash
python3 scripts/dm-doc.py docs/reflex-1-0-0.xml > docs/data-model.md
python3 scripts/dm-schema.py docs/reflex-1-0-0.xml | rustfmt --edition 2021 > src/usp/schema.rs
```

## Rules the code holds to

- Every probe and the collector push work over IPv4 and IPv6.
- When the environment withholds something (an ICMP socket, a Broker, a
  route), the agent reports that and keeps measuring the rest. It never
  runs host tools to measure.
- Probe intervals carry a random phase, and defaults target
  infrastructure the ISP runs.

## Pull requests

Pull requests are squash-merged, so the title becomes the commit
subject. It reads `type(area): summary`, for example
`fix(dns): time out a query the resolver never answers`. `feat`, `fix`
and `perf` reach the changelog.

Do not include device serial numbers, addresses, credentials or an
operator's name in an issue, a pull request or a test fixture.
