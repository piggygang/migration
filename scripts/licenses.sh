#!/usr/bin/env bash
# Holds every dependency's license to the repository's list, as CI's
# `licenses` job runs it: cargo-deny with deny.toml on the two Rust
# workspaces, the program's and scripts/table's. The tests' and the build's
# dependencies count too, and so do the repository's own packages: each
# manifest names its license. It also holds the Metaplex license in LICENSES/
# to the text that the crates under it have.
#
#   scripts/licenses.sh
#
# A dependency under a license that isn't on the list fails the check, and so
# does one that names none. Replace it, or allow its license in deny.toml
# with the reason: as an exception for that crate unless the license is
# permissive. Needs cargo-deny (README, "Toolchain") and jq, and network
# access the first time cargo-deny fetches the crates.
set -euo pipefail

cd "$(dirname "$0")/.."

die() {
  echo "error: $*" >&2
  exit 1
}

for tool in cargo-deny jq; do
  command -v "$tool" >/dev/null || die "$tool is not on PATH"
done

for manifest in Cargo.toml scripts/table/Cargo.toml; do
  echo "$manifest"
  cargo deny --locked --manifest-path "$manifest" check licenses
done

# The license of the Metaplex crates asks for a copy of it with whatever is
# distributed of the program (deny.toml): the repository's copy is each
# crate's LICENSE byte for byte.
copy=LICENSES/LicenseRef-Metaplex-NFT-1.0.txt
echo "$copy"
packages=$(cargo metadata --locked --format-version 1) || die "could not read Cargo.toml"
for crate in mpl-core mpl-token-metadata; do
  crate_manifest=$(
    jq -er --arg crate "$crate" '.packages[] | select(.name == $crate) | .manifest_path' <<<"$packages"
  ) || die "the program isn't built with $crate: does it still need $copy?"
  cmp "${crate_manifest%/*}/LICENSE" "$copy" ||
    die "$copy isn't $crate's LICENSE: read the new text, then copy it"
done
echo "licenses ok"
