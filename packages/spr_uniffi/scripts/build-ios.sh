#!/usr/bin/env bash
# Builds the library for iOS and packs it with the generated Swift bindings:
#
#   <out-dir>/SprMobileFFI.xcframework   the static library, device and simulator
#   <out-dir>/SprMobile.swift            the bindings; compile them into the app
#                                        or a module of its own
#
# Needs Xcode and the Rust targets it builds (`rustup target add ...`).
# SPR_UNIFFI_IOS_SIMULATORS names the simulator targets, both by default; one
# is enough for a local build.
#
# The app links Metal beside it (and Foundation, as every Swift app does).
set -euo pipefail

out="${1:?usage: build-ios.sh <out-dir>}"
crate="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# The oldest iOS the Flutter package's library is built for.
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-15.0}"
device="aarch64-apple-ios"
read -r -a simulators <<<"${SPR_UNIFFI_IOS_SIMULATORS:-aarch64-apple-ios-sim x86_64-apple-ios}"

# Without Xcode's Metal compiler the prover's build falls back, silently, to
# compiling its shaders on the device, seconds to minutes at the first proof.
# SPR_UNIFFI_ALLOW_RUNTIME_SHADERS=1 builds that way on purpose, for a
# library that will never prove on the device.
if [[ -z "${SPR_UNIFFI_ALLOW_RUNTIME_SHADERS:-}" ]] && ! xcrun -sdk iphoneos metal --version >/dev/null 2>&1; then
  echo "Xcode's Metal toolchain is missing: xcodebuild -downloadComponent MetalToolchain" >&2
  echo "(or set SPR_UNIFFI_ALLOW_RUNTIME_SHADERS=1 to compile the shaders on the device)" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
out="$(cd "$out" && pwd)"

"$crate/scripts/generate.sh" "$work/swift" swift >/dev/null
target="$(cd "$crate" && cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"

for triple in "$device" "${simulators[@]}"; do
  (cd "$crate" && cargo build --release --package spr-uniffi --lib --target "$triple")
done

# A module map in a folder named after its module, so that two frameworks'
# maps never meet in one headers folder.
headers="$work/headers/SprMobileFFI"
mkdir -p "$headers"
cp "$work/swift/SprMobileFFI.h" "$headers/"
cp "$work/swift/SprMobileFFI.modulemap" "$headers/module.modulemap"

simulator="$work/simulator/libspr_uniffi.a"
mkdir -p "$(dirname "$simulator")"
slices=()
for triple in "${simulators[@]}"; do slices+=("$target/$triple/release/libspr_uniffi.a"); done
lipo -create "${slices[@]}" -output "$simulator"

rm -rf "$out/SprMobileFFI.xcframework"
xcodebuild -create-xcframework \
  -library "$target/$device/release/libspr_uniffi.a" -headers "$work/headers" \
  -library "$simulator" -headers "$work/headers" \
  -output "$out/SprMobileFFI.xcframework" >/dev/null
cp "$work/swift/SprMobile.swift" "$out/"

echo "$out/SprMobileFFI.xcframework"
echo "$out/SprMobile.swift"
