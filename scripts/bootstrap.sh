#!/usr/bin/env bash
# One-command, idempotent development environment setup.
set -euo pipefail

cd "$(dirname "$0")/.."

log() { printf '==> %s\n' "$*"; }
die() { printf 'bootstrap: %s\n' "$*" >&2; exit 1; }

command -v git >/dev/null || die "git is required"
command -v docker >/dev/null || die "docker is required (cross builds run in it)"
command -v rustup >/dev/null || die "rustup is required: https://rustup.rs"

log "checking toolchain"
rustup show active-toolchain >/dev/null
rustup component list --installed | grep -q '^rustfmt' || rustup component add rustfmt
rustup component list --installed | grep -q '^clippy' || rustup component add clippy

log "fetching dependencies"
cargo fetch --locked

log "verifying"
cargo fmt --check
cargo clippy --all-targets -q -- -D warnings
cargo test -q

log "bootstrap complete"
