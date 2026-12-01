//! Swift and Kotlin bindings for the Zolana mobile wallet.
//!
//! The wallet itself is the `spr-mobile` crate, the one the Flutter package
//! binds with flutter_rust_bridge. This crate exports the same wallet through
//! [UniFFI](https://mozilla.github.io/uniffi-rs/), which generates a Swift
//! module and a Kotlin package from it: for a native iOS or Android app, or
//! for a React Native or Kotlin Multiplatform module on top of them.
//!
//! It adds no wallet behaviour. What it decides is the shape of the boundary:
//!
//! - every wallet call is `async` and runs on a thread of this library's own
//!   ([`worker`]), so no caller's thread is held while the wallet reads,
//!   decrypts or proves; a call cannot be cancelled, only no longer waited
//!   for;
//! - the application's HTTP client is a [`SprTransport`] it implements;
//! - failures arrive as [`WalletError`], with their fields;
//! - the wallet crate's records and enums are declared again here under
//!   their own names ([`mirror`]), and a change to one of them there fails
//!   this crate's build.

mod error;
mod mirror;
mod prover;
mod transport;
mod types;
mod wallet;
mod worker;

pub use error::WalletError;
pub use prover::{ListenerError, LocalProver, ProvingKeyListener, ProvingKeys};
pub use transport::{SprTransport, TransportError};
pub use types::*;
pub use wallet::{CachedOutput, PreparedTransaction, SprWallet};

use mirror::Mirror;

uniffi::setup_scaffolding!();

/// The version of the wallet crate these bindings were built with.
#[uniffi::export]
pub fn sdk_version() -> String {
    spr_mobile::sdk_version()
}

/// Where the proving keys are downloaded from unless
/// `WalletConfig.proving_key_url` or a catalog says otherwise.
#[uniffi::export]
pub fn default_proving_keys_url() -> String {
    spr_mobile::DEFAULT_PROVING_KEYS_URL.to_string()
}

/// The Zolana derivation message the wallet's signer signs once, with
/// Ed25519, to open the wallet of `solana_pubkey`. Never sign it for anyone
/// else: the signature is the seed of the wallet's nullifier and viewing
/// keys.
#[uniffi::export]
pub fn derivation_message(solana_pubkey: String) -> Result<Vec<u8>, WalletError> {
    spr_mobile::derivation_message(solana_pubkey).map_err(Mirror::mirror)
}

/// The Poseidon hash of 1 to 12 inputs of 32 bytes each, as the shielded
/// pool computes it.
#[uniffi::export]
pub fn poseidon_hash(inputs: Vec<Vec<u8>>) -> Result<Vec<u8>, WalletError> {
    spr_mobile::poseidon_hash(inputs).map_err(Mirror::mirror)
}

/// The address of the cache account a sponsor's `target` names.
#[uniffi::export]
pub fn cache_address(target: CacheTarget) -> Result<String, WalletError> {
    let target: spr_mobile::CacheTarget = target.mirror();
    target.cache_address().map_err(Mirror::mirror)
}
