# Zolana Mobile SDK

A Flutter SDK for private Zolana payments on Android and iOS. `SprWallet`
registers, shields, sends privately and unshields, building every
transaction with the Zolana Rust client and proving it on the device with
zopro, a Groth16 prover in Rust for gnark's keys (on the GPU where there is
one), or through the application's backend with the proof verified on the
device. The Solana key stays with the application's signer.

Targets the finalized ceremony keys and signed-policy protocol in
[Zolana #521](https://github.com/helius-labs/zolana/pull/521).

Pins Zolana commit `c5297afa13e8bfb6edadf6408304ef3fc2f8c676` and shielded-pool program
`ring1GaLCuJnkUMVkX2JeZLTTX17wKsV4fZmPVzXANW`. Applications supply indexer and
remote prover URLs with a reviewed TEE policy.
Remote configuration requires `proverTeeNetwork` (an SDK-pinned signed policy)
or a reviewed static `proverTeePolicy`. Missing policy fails before HTTP.
Deployment endpoints are configured by the application.
See [SDK configuration](packages/spr_mobile/README.md). Earlier programs'
notes and pending transactions require their matching SDK and deployment.

## Layout

- `packages/spr_mobile/native/spr-mobile`: the native wallet, the
  on-device prover and the proving-key store.
- `packages/spr_mobile`: the Flutter plugin, and an example devnet wallet.
- `packages/spr_uniffi`: Swift and Kotlin bindings of the same native wallet,
  generated with UniFFI, for apps that are not Flutter's
  ([README](packages/spr_uniffi/README.md)).
- `fixtures`: a 2→2 `/prove` request built with the Zolana prover's test
  helpers, and the Helius prover's response to it.
- `scripts`: asset staging.

The generated native library keeps Mopro's internal
`mopro_flutter_bindings` stem. Applications import the public Dart package as
`package:spr_mobile/spr_mobile.dart`.

## Demo

The example is a private wallet on Zolana devnet with two built-in demo accounts,
A and B, so one phone can pay itself privately. Their keys are public in
`example/lib/demo_keys.dart`: fund them with devnet SOL only, for example from
faucet.solana.com. The wallet screen switches between SOL and TEST, a devnet
SPL Token mint the demo accounts hold 1,000 of (`example/lib/demo_assets.dart`;
account A is its mint authority). The first send downloads the proving key for
its shape into app storage; later sends reuse it. Before signing a send or
unshield, the example checks the message's output commitments and public
transfers against the original payment request, using output openings from
the SDK. This policy lives in `example/lib/spend_checks.dart`.

Install Flutter and the platform toolchain. Then:

```sh
./scripts/stage-demo-assets.sh   # the proof benchmark's 2→2 key
cd packages/spr_mobile/example
flutter pub get
flutter run --release -d YOUR_DEVICE_ID --dart-define=ZOLANA_API_KEY=...
```

To send privately from A to B on a device or simulator, proving there, merge
B's notes, and shield, send and unshield the demo token:

```sh
flutter test integration_test/devnet_wallet_test.dart -d DEVICE \
  --dart-define=ZOLANA_E2E=true --dart-define=ZOLANA_API_KEY=...
```

`ZOLANA_API_KEY` is a Helius key: the example reaches Solana devnet RPC and
the devnet-e indexer and prover through Helius with it. It is compiled into
that build only; do not commit it.

The build uses the precompiled native libraries (see below). When no release
matches the sources, it builds them from source with Rust. Android source builds need the NDK version Flutter selects (28.2.13676358
for Flutter 3.47), installed through Android Studio's SDK Manager. Set both
variables to its directory before running Flutter:

```sh
export ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/28.2.13676358"
export ANDROID_NDK_ROOT="$ANDROID_NDK_HOME"
```

`stage-demo-assets.sh` downloads the benchmark's checksum-locked zopro key.
The wallet itself downloads the zopro key of each shape on demand.

## Validation

```sh
cargo test --workspace
cd packages/spr_mobile
flutter pub get
flutter analyze
flutter test
cd example
flutter pub get
flutter analyze
```

After staging assets, run the real proof test with:

```sh
cargo test -p spr-mobile proves_the_staged_request -- --ignored
```

## Rust dependencies

The Flutter-facing crate pins `mopro-ffi` to `sergeytimoshin/mopro` revision
`c1071f96fa5a28dca8e567dd3944331047450a2b`. The prover is `zopro-prover`: the
request to the circuit's inputs, the arithmetic, and the proof verified and
encoded as gnark's verifier reads it; gnark itself runs only offline, where
the circuits are compiled and the keys made. Protocol crates `spr-hasher`,
`spr-keypair`, and `spr-transaction` are pinned to one Zolana revision,
which must be on Zolana `main`.

## Precompiled binaries

The `Precompiled binaries` workflow runs on every push to `main`:

1. It computes the crate hash of `packages/spr_mobile/rust` and its path
   dependency `native/spr-mobile`.
2. It builds the library for Android (`aarch64`, `armv7`, `x86_64`) and iOS
   (device, `arm64` and `x86_64` simulator).
3. It signs every file and uploads it to the release `precompiled_<hash>`.
   Targets that the release already has are skipped.
4. It builds the example app for Android and iOS without Rust, from the
   uploaded files only.

The signing key is the repository secret `CARGOKIT_PRIVATE_KEY`, 64 bytes as
hex. Its public key is pinned in `packages/spr_mobile/rust/cargokit.yaml`. To
rotate the key, run `dart run build_tool gen-key` in
`packages/spr_mobile/cargokit/build_tool`, then replace the secret and the
public key together. Releases signed with the old key stop verifying.

## Wallet implementation

[`wallet.rs`](packages/spr_mobile/native/spr-mobile/src/wallet.rs) holds
the wallet state and public re-exports.
Its modules separate account setup, balances, note descriptions, deposits,
spends, merges, cache run policy, prepared snapshots, submission, activity
history and activity lookup. Unit tests live in `wallet/tests/` and
module-specific `tests.rs` files.

Mobile resolves ordered note IDs, builds cached merges, verifies cache accounts,
and reads activity for a single signature. These helpers stay private to the
wallet modules. The SDK supplies the transaction, proving and decryption
primitives.

## Current boundary

`SprWallet` builds and proves transactions; the application signs them, and
either the wallet or the application sends them. `LocalProver.prove`
remains for callers that assemble their own `/prove` requests. The wallet holds
SOL and the SPL tokens the shielded pool has registered, keeps its state in
memory, and merges notes on request.

The end-to-end wallet tests register, deposit, prove a private transfer on this
machine, check the recipient's balance, and unshield from a second, stale
session of the sender; merge notes; and deposit, transfer and withdraw an SPL
token. Zolana's devnet-e deployment runs the pinned release; the demo accounts
avoid devnet airdrop limits once funded. `ZOLANA_E2E_MINT` names the token: the
demo token `Y8FDajuDMQWu7d5ES3jbZ67NzZta266WuFgQ92N4yd6`, which account A
mints; without it the test creates a mint and registers it with the shielded
pool:

```sh
ZOLANA_E2E_RPC_URL="https://beta-devnet.helius-rpc.com/?api-key=$API_KEY" \
ZOLANA_E2E_INDEXER_URL="https://devnet.helius-rpc.com/v1/spr?api-key=$API_KEY" \
ZOLANA_E2E_PROVER_URL="https://devnet.helius-rpc.com/v1/spr?api-key=$API_KEY" \
ZOLANA_E2E_TEE_NETWORK=devnet \
ZOLANA_E2E_SENDER_SEED=a0a60f24c56c18101be405cc2ddb750d88961c1ee781bd17cd174fe1f5ff55dd \
ZOLANA_E2E_RECIPIENT_SEED=7138835c906af341f4eec548684b5204d5b617b19573a0dd758050982601bb67 \
ZOLANA_E2E_MINT=Y8FDajuDMQWu7d5ES3jbZ67NzZta266WuFgQ92N4yd6 \
cargo test -p spr-mobile --release --test wallet_flow -- --ignored --nocapture --test-threads 1
```

A local cluster started by `just` in the zolana repository works as well.

See `packages/spr_mobile/README.md` for the ownership, lock/discard, completion,
and prepared-key lifetime contract. Closing drains work; it does not promise
instant native cancellation or secure erasure of all Dart copies.

## Distribution checks

```sh
bash scripts/test-consumer.sh android
bash scripts/test-consumer.sh ios
ZOLANA_TEST_DEVICE=emulator-5554 bash scripts/test-consumer.sh device
```

These build a separate extracted-package consumer with fresh Dart dependency
resolution. The device check initializes the native bridge, generates a real
proof, checks safe errors, and closes a prover during a warm proof. CI runs the
device check on Android emulators and an iOS simulator.
