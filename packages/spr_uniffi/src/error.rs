//! What a wallet call reports when it fails, as data: Swift throws it and
//! Kotlin raises it with its fields, so the application reads them instead of
//! parsing a message.

use std::fmt;

use crate::mirror::mirror_enum;

mirror_enum! {
    /// Every failure a wallet call reports. Amounts are in base units,
    /// accounts and mints base58. No variant carries key material.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
    pub enum WalletError {
        /// The spendable notes of the asset do not cover `requested`.
        InsufficientPrivateBalance { requested: u64, available: u64 },
        /// `amount` needs more than `max_inputs` notes. Merge first.
        MergeRequired { amount: u64, max_inputs: u64 },
        /// The notes that cover the amount are on more trees than a spend
        /// takes. Merge first.
        TooManyInputTrees { trees: u64, max_trees: u64 },
        /// A spend of zero.
        AmountZero,
        /// A spend with no outputs.
        NoOutputs,
        /// Fewer than two notes of `mint` are free to merge on any one tree.
        NothingToMerge { mint: Option<String> },
        /// This account's user record does not enable merging.
        MergingDisabled,
        /// The indexer is behind the RPC's confirmed slot, so the wallet's
        /// notes could include one already spent. Try again shortly.
        IndexerBehind { indexer_slot: u64, rpc_slot: u64 },
        /// The chain already spent a note this transaction spends. Prepare
        /// it again once the indexer has the spend.
        NotesAlreadySpent,
        /// Only notes a prepared spend reserves would cover `amount`.
        NotesReserved { amount: u64 },
        /// `recipient` has not registered a shielded address.
        RecipientNotRegistered { recipient: String },
        /// The user registry holds other keys for `owner`.
        RegistrationConflict { owner: String },
        /// The shielded pool has not registered `mint`.
        AssetNotSupported { mint: String },
        /// `mint` is not in `WalletConfig.mints`.
        MintNotConfigured { mint: String },
        /// `mint` is not a base58 key.
        InvalidMint { mint: String },
        /// The configured token program of `mint` is neither SPL Token nor
        /// Token-2022.
        InvalidTokenProgram { mint: String, token_program: String },
        /// `value` is not a base58 public key.
        InvalidPubkey { value: String },
        /// `WalletConfig.max_spend_inputs` is outside 1 to `limit`.
        InvalidMaxSpendInputs { max_inputs: u64, limit: u64 },
        /// The derivation signature is not the account's signature over the
        /// derivation message.
        InvalidDerivationSignature,
        /// The saved keys are malformed or do not match their public keys.
        InvalidWalletKeys,
        /// The Solana RPC client could not be built.
        TransportFailed { message: String },
        /// A signature is not 64 bytes, not base58, or not the signer's
        /// signature over the message.
        SignatureInvalid,
        /// `submit` received `got` signatures for `expected` signers.
        SignatureCountMismatch { expected: u64, got: u64 },
        /// Solana did not confirm the transaction within the wait.
        TransactionNotConfirmed { signature: String },
        /// Kept for older SDK versions; missing history now reports
        /// `TransactionOutcomeUnknown`.
        TransactionExpired { signature: String },
        /// History could not establish a confirmed outcome. Keep the
        /// signature and check again: an expired blockhash does not prove
        /// the payment never succeeded.
        TransactionOutcomeUnknown { signature: String, message: String },
        /// Remote proving was asked for and `WalletConfig.prover_url` is not
        /// set.
        RemoteProverMissing,
        /// Remote proving needs an application-supplied policy.
        ProverPolicyMissing,
        /// The remote prover's response is not a proof of the pinned key.
        ProofMalformed,
        /// The proof does not verify against the pinned verifying key.
        ProofInvalid,
        /// The device prover could not prove the request.
        ProofFailed,
        /// Another proof is running, or a `LocalProver` holds the slot.
        ProverBusy,
        /// The prepared prover was released.
        ProverClosed,
        /// The prover state of this process is unusable.
        ProverUnavailable,
        /// The proving key could not be loaded.
        ProverLoadFailed,
        /// The prepared circuit's shape is not one the wallet proves.
        UnsupportedCircuit,
        /// Raised by the Flutter package's Dart layer for a plaintext Solana
        /// RPC URL; never by this binding, which checks no URL.
        RpcUrlInsecure { url: String },
        /// As `RpcUrlInsecure`, for the indexer URL.
        IndexerUrlInsecure { url: String },
        /// As `RpcUrlInsecure`, for the proving key host.
        ProvingKeyUrlInsecure { url: String },
        /// As `RpcUrlInsecure`, for the remote prover.
        ProverUrlInsecure { url: String },
        /// The lockfile pins no key named `name`.
        ProvingKeyUnknown { name: String },
        /// The download catalog is malformed, ambiguous, or combined with a
        /// key URL override.
        ProvingKeyCatalogInvalid,
        /// The lockfile pins another hash for `name` than the verifying key
        /// expects.
        ProvingKeyMismatch { name: String },
        /// The key `name` could not be downloaded.
        ProvingKeyDownloadFailed { name: String },
        /// The downloaded key `name` does not hash to the pinned value.
        ProvingKeyCorrupt { name: String },
        /// The key store could not read or write `path`.
        ProvingKeyStoreFailed { path: String },
        /// Poseidon takes 1 to 12 inputs.
        PoseidonInputCountInvalid { count: u64 },
        /// Poseidon input `index` has `length` bytes; each input is 32.
        PoseidonInputLengthInvalid { index: u64, length: u64 },
        /// Kept for the Flutter package, whose wallet can hold a signer.
        SignerMissing,
        /// Kept for the Flutter package, whose wallet can hold a signer.
        SignerMismatch { wallet: String, signer: String },
        /// Kept for the Flutter package, whose wallet can hold a signer.
        UnexpectedSigners { signers: Vec<String> },
        /// The wallet was closed.
        WalletClosed,
        /// Any other failure of the Zolana client: the error and its causes,
        /// without key material, with `api-key` values masked.
        Client { message: String },
    }
}

impl fmt::Display for WalletError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, formatter)
    }
}

impl std::error::Error for WalletError {}
