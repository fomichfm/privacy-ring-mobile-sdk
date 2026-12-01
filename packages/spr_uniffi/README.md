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
  a UI thread included. Calls that read notes or prepare a deposit, a spend or
  a merge run one at a time per wallet; the others run beside each other.
  Only the getters of a `PreparedTransaction` and a `CachedOutput`,
  `LocalProver.loadMs()` and the four free functions are synchronous.
- **The application brings the HTTP client**, as a `SprTransport`: one
  `send(request)` that returns the server's response whatever its status, and
  throws `TransportError.Failed` only when there is none. It is where the app
  adds its API key, its certificate pinning and its proxy. The wallet waits
  for the answer on its own thread, so `send` may run anywhere; it must not
  call the wallet. There is no default transport here (the Flutter package
  has one); a few lines over `URLSession` or OkHttp are one. Read
  `TransportRequest`'s fields before writing it: a proof request's body holds
  the wallet's nullifier secret, and a proving-key download names a file to
  stream into.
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
| `SprWallet.discard()` | `close()` | A generated Kotlin object already has a `close()`, which frees its handle |
| `LocalProver.release()` | `close()` | The same |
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
  of its own, and link CoreFoundation, Security, Foundation and Metal with
  `-lresolv -lc++`. Built for iOS 15, as the Flutter package's library is.
- **Android**: `jniLibs` and the Kotlin source go into a Gradle module that
  depends on `net.java.dev.jna:jna:<version>@aar` and on kotlinx-coroutines.
  API 24, 16 KB pages.

Nothing is published yet: no Swift package, no Maven artifact and no
precompiled binaries. The library is the whole wallet, the on-device prover
included, as the Flutter package's is.

## Tests

```sh
cargo test -p spr-uniffi     # the boundary, driven from Rust
scripts/test-swift.sh        # the generated Swift, compiled and run on this Mac
scripts/test-kotlin.sh       # the generated Kotlin, compiled and run on the JVM
```

The Swift and Kotlin tests each implement a transport in their language, open
a wallet, read through it, make calls at once, and catch each kind of failure.
They need no network, no simulator and no emulator. `test-kotlin.sh` needs
`kotlinc` and a JDK 17 or newer, and downloads two pinned jars once.
