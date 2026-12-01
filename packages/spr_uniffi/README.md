# Zolana wallet for Swift and Kotlin

Swift and Kotlin bindings for the Zolana mobile wallet: the same Rust wallet
the Flutter package binds (`packages/spr_mobile/native/spr-mobile`), exported
through [UniFFI](https://mozilla.github.io/uniffi-rs/). For a native iOS or
Android app, or for a React Native or Kotlin Multiplatform module built on the
two.

The crate adds no wallet behaviour. Registration, deposits, private and public
spends, merges, balances, history and proving are the wallet crate's, and
[its README](../spr_mobile/README.md) is the reference for what each call
does. This page covers what differs at this boundary.

```swift
let wallet = try await SprWallet.open(
    config: WalletConfig(rpcUrl: rpcUrl, indexerUrl: indexerUrl, provingKeyDir: keysDir),
    solanaPubkey: account,
    derivationSignature: signature,   // the account's signature over derivationMessage(account)
    transport: transport              // your SprTransport
)
let balances = try await wallet.balances()
let spend = try await wallet.prepareSpend(
    outputs: [.private(recipient: registeredAccount, amount: 100_000_000)],
    feePayer: sponsor
)
// Show spend.operation() and spend.feePayer(), sign spend.message() with each
// of spend.signers(), then:
let sent = try await wallet.submit(pending: spend, signatures: signatures)
```

```kotlin
val wallet = SprWallet.open(
    WalletConfig(rpcUrl = rpcUrl, indexerUrl = indexerUrl, provingKeyDir = keysDir),
    account,
    signature,
    transport,
)
val balances = wallet.balances()
val spend = wallet.prepareSpend(
    outputs = listOf(Output.Private(registeredAccount, 100_000_000uL)),
    feePayer = sponsor,
)
val sent = wallet.submit(spend, signatures)
```

## What the boundary decides

- **Every wallet call is `async` (`suspend` in Kotlin) and runs on a thread of
  the library's own.** The wallet's calls block for seconds: they read the
  indexer, decrypt notes and prove. No caller's thread is held while they do,
  a UI thread included. Only the getters of a `PreparedTransaction` and a
  `CachedOutput`, `LocalProver.loadMs()` and the free functions are
  synchronous.
- **One long call holds up the others.** A call that reads notes or prepares
  a transaction has the wallet to itself while it runs; the rest share it
  with each other and wait for one that has it to itself. A proof, or a
  `submit` waiting for confirmation, therefore delays what is called after
  it. `shieldedAddress()` alone never waits. (The Flutter package runs every
  call one at a time.)
- **A call cannot be cancelled.** Cancelling the Swift task does nothing: the
  `await` runs to its end. Cancelling the Kotlin coroutine stops the wait,
  not the call: the work finishes on the library's thread. A cancelled
  `submit` may still send, so ask `waitForTransaction` before preparing the
  payment again. A prepare call nobody waits for any more has its reserved
  notes released; a cancelled `restorePreparedTransaction` keeps its notes
  reserved, since that transaction's outcome is not known.
- **The application brings the HTTP client**, as a `SprTransport`: one
  `send(request)` that returns the server's response whatever its status, and
  throws `TransportError.Failed` only when there is none. It is where the app
  adds its API key, its certificate pinning and its proxy. There is no
  default transport here (the Flutter package has one); a few lines over
  `URLSession` or OkHttp are one. What it has to respect:
  - `send` must always end. The wallet waits for it with no limit of its
    own, holding its turn: one that never returns stops every later call and
    keeps `discard()` from finishing. Bound each request, by `timeoutMs` when
    it has one and by your own limit when it has none.
  - It may run on any thread, and must not call the wallet.
  - Throw `TransportError.Failed` itself, with a reason that holds no URL,
    token or header: the reason ends up in `WalletError.Client`, where only
    `api-key=` values are masked. Any other error is caught and reported by
    its description, which for a networking error can hold the URL.
  - A proof request's body holds the wallet's nullifier secret, and a
    proving-key download names a file to stream into.
  - No URL is checked here: a plaintext `http://` endpoint reaches `send` as
    it is. The Flutter package's transport refuses one, and the four
    `...UrlInsecure` errors are only ever raised there.
- **The application signs.** `SprWallet` holds no signer, so it has the
  `prepare...` calls and none of the Flutter package's one-call `register`,
  `deposit` and `spend`: it prepares, the app signs `message()` with each of
  `signers()`, and `submit` or `confirm` finishes. The Solana key never
  enters the library.
- **Failures are data**: a call throws `WalletError` (`WalletException` in
  Kotlin) with the wallet crate's variants and fields.
- **The wallet crate's records and enums are declared again in this crate**
  (`src/types.rs`, `src/error.rs`), because UniFFI derives work only on a
  crate's own types and the wallet crate carries no binding attributes but
  Flutter's. The conversions name every field and variant, so a change to
  one of them in the wallet crate fails this crate's build until it follows.

Names that differ from the Flutter package:

| Here | Flutter | Why |
| --- | --- | --- |
| `SprWallet.discard()` | `close()` | A generated Kotlin object already has a `close()`, which frees its handle. It also differs: from the call on, every other call fails with `WalletClosed`, but the calls already running finish and answer, and their requests are not failed |
| `LocalProver.release()` | `close()` | The same name clash |
| `ProvingKeyListener.onProgress` | a `progress` closure | It may throw: a listener that throws stops the download, as returning `false` does |
| `reason` on `WalletException.Client`, `.TransportFailed` and `.TransactionOutcomeUnknown` (Kotlin only; Swift keeps `message`) | `message` | A Kotlin exception already has a `message` (`uniffi.toml`) |

## The derivation signature

`derivationMessage(account)` is signed once, with Ed25519, by the Solana key;
the signature is the seed of the wallet's nullifier and viewing keys. It has to
be the same signature every time, which RFC 8032 Ed25519 gives. Apple's
CryptoKit (`Curve25519.Signing`) does not: it adds randomness, so two
signatures over the same message differ, both valid, and each would open a
different wallet. Sign with a deterministic implementation, or sign once, save
`exportKeys()` in the Keychain and open with `openWithKeys` afterwards.

## Building

Rust (stable), and per platform Xcode or the Android NDK.

```sh
# Swift and Kotlin sources from the library built for this machine
scripts/generate.sh out

# iOS: out/SprMobileFFI.xcframework and out/SprMobile.swift
rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
scripts/build-ios.sh out

# Android: out/jniLibs/<abi>/libspr_uniffi.so and out/kotlin/
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
ANDROID_NDK_HOME=... scripts/build-android.sh out
```

- **iOS**: add the XCFramework and `SprMobile.swift` to the app or to a module
  of its own, and link Metal. Built for iOS 15, as the Flutter package's
  library is. `build-ios.sh` needs Xcode's Metal toolchain
  (`xcodebuild -downloadComponent MetalToolchain`) and stops without it: the
  prover would otherwise compile its shaders on the device, at the first
  proof.
- **Android**: `jniLibs` and the Kotlin source go into a Gradle module that
  depends on `net.java.dev.jna:jna:<version>@aar` and on kotlinx-coroutines.
  API 24, 16 KB pages.

The library is the whole wallet, the on-device prover included, as the
Flutter package's is. It also carries the flutter_rust_bridge runtime, which
the wallet crate depends on unconditionally: unused here, and a
duplicate-symbol clash if both this library and the Flutter one are linked
statically into one binary.

## Precompiled binaries

The `Precompiled bindings` workflow runs both build scripts on every push to
`main` and uploads what they make to the GitHub release `uniffi_<hash>`:

| File | Holds |
| --- | --- |
| `spr-uniffi-ios.zip` | `SprMobileFFI.xcframework` (device, and the simulator for arm64 and x86_64) and `SprMobile.swift` |
| `spr-uniffi-android.zip` | `jniLibs/<abi>/libspr_uniffi.so` for arm64-v8a, armeabi-v7a and x86_64, and `kotlin/` |

Each has its SHA-256 beside it, `<file>.sha256`. The hash in the release's
name is of the sources the library is built from, as committed: this crate,
the wallet crate, the workspace's `Cargo.toml` and `Cargo.lock`.
`scripts/release-tag.sh` prints the name for the checked-out commit. Commits
that leave those sources alone share a release, and an archive in it is never
replaced.

An app pins a release and the checksum of its archive, and checks it after
the download:

```sh
tag=uniffi_...   # scripts/release-tag.sh, or the repository's releases
curl -fsSLO "https://github.com/helius-labs/privacy-ring-mobile-sdk/releases/download/$tag/spr-uniffi-ios.zip"
echo "<the pinned sha256>  spr-uniffi-ios.zip" | shasum -a 256 -c
```

The archives are not signed, unlike the Flutter package's libraries: the
pinned checksum is what ties an app to one build. Not published yet: a Swift
package and a Maven artifact.

## Secrets

The bindings add no logging and no `Debug` output of a key, an opening or a
request. They do add copies: UniFFI carries every byte string across the
boundary through a buffer it does not clear, so the derivation signature,
`WalletKeys`, output openings and a prepared transaction's snapshot each
exist once more in freed memory than in the wallet crate alone, beside the
copies Swift and Kotlin keep. A proving key the wallet loaded stays loaded
while a `ProvingKeys` handle lives, also after `discard()`.

## Tests

```sh
cargo test -p spr-uniffi     # the boundary, driven from Rust
scripts/test-swift.sh        # the generated Swift, compiled and run on this Mac
scripts/test-kotlin.sh       # the generated Kotlin, compiled and run on the JVM
```

The Swift and Kotlin tests each implement a transport in their language, open
a wallet, read through it, make calls at once, hand a prepared transaction
back to the wallet, and catch each kind of failure.
They need no network, no simulator and no emulator. `test-kotlin.sh` needs
`kotlinc` and a JDK 17 or newer, and downloads two pinned jars once.
