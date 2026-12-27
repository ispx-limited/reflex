# Releases

Each release publishes, from this repository's release workflow:

- Static binaries for armv7, aarch64 and x86_64, and one for armv7 with
  the `broadcom-wl` pack compiled in, with `SHA256SUMS`, on the GitHub
  release. Each carries a build provenance attestation:
  `gh attestation verify reflex-aarch64-unknown-linux-musl --repo ispx-limited/reflex`.
- An OCI image, with every chipset pack compiled in, for the same three
  architectures at
  `ghcr.io/ispx-limited/reflex:<version>`, signed with cosign's keyless
  signing. The release's `image.txt` gives the digest:

  ```bash
  cosign verify ghcr.io/ispx-limited/reflex@sha256:<digest> \
    --certificate-identity-regexp '^https://github.com/ispx-limited/reflex/' \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com
  ```

Each architecture's image is also tagged by itself, `<version>-amd64`,
`<version>-arm64` and `<version>-armv7`, and signed. prplOS 5.2.1 cannot
pull the multi-architecture tag and needs one of these.
`images-by-architecture.txt` on the release lists them by digest.

For the [script](../guides/script.md): `reflex.sh` and its recipes, attested as the
binaries are, and the receiver as `reflex-receiver` binaries and a signed
image, `ghcr.io/ispx-limited/reflex-receiver:<version>`, for arm64 and
amd64.

No gateway we know of checks these at install. They are for whoever
serves the package to the gateway to check first.

## Build it yourself

```bash
docker build --target binaries -o out .     # static musl binaries per architecture, and an armv7 build with the broadcom-wl pack compiled in
docker buildx build --platform linux/arm/v7,linux/arm64,linux/amd64 -t reflex .
```

A build with `--no-default-features` leaves TLS out, is about 1 MB smaller,
and reports to `http://` addresses only.
