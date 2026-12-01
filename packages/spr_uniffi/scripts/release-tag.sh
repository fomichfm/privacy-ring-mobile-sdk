#!/usr/bin/env bash
# Prints the name of the GitHub release that holds the precompiled library of
# the checked-out commit: `uniffi_` and a hash of what the library is built
# from, as committed (this crate, the wallet crate, the workspace's manifest
# and lockfile). Commits that leave those alone share a release.
set -euo pipefail

root="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
hash="$(git -C "$root" rev-parse \
  HEAD:packages/spr_uniffi \
  HEAD:packages/spr_mobile/native/spr-mobile \
  HEAD:Cargo.toml \
  HEAD:Cargo.lock | git hash-object --stdin)"
echo "uniffi_${hash:0:32}"
