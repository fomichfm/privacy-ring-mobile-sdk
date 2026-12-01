//! The records and enums the bindings carry: the wallet crate's own, declared
//! again for UniFFI (see [`crate::mirror`]). Amounts are in base units,
//! accounts and mints base58, and `mint` is `None` for SOL throughout. The
//! wallet crate documents each in full.

use std::collections::HashMap;

use crate::mirror::{mirror_enum, mirror_record};

mirror_enum! {
    /// Where a spend or a merge is proved.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
    pub enum Proving {
        /// On the device, with the pinned proving key for its shape.
        Local,
        /// By the prover at `WalletConfig.prover_url`, through the
        /// application's transport. It receives the witness, the wallet's
        /// nullifier secret included.
        Remote,
    }
}

mirror_enum! {
    /// Selects a network's signed prover policy and its SDK-pinned signers.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
    pub enum ProverTeeNetwork {
        Mainnet,
        Devnet,
    }
}

mirror_record! {
    /// An SPL mint the wallet holds and the token program that owns it (SPL
    /// Token or Token-2022).
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct MintConfig {
        pub mint: String,
        pub token_program: String,
    }
}

mirror_record! {
    /// Where the wallet reads chain state, where it proves and where it keeps
    /// proving keys.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct WalletConfig {
        pub rpc_url: String,
        pub indexer_url: String,
        /// Directory for downloaded proving keys; keep it across launches.
        pub proving_key_dir: String,
        /// Overrides the SDK's proving key host.
        #[uniffi(default = None)]
        pub proving_key_url: Option<String>,
        /// A `/proving-keys` JSON catalog; not with `proving_key_url`.
        #[uniffi(default = None)]
        pub proving_key_catalog: Option<String>,
        /// Where spends are proved unless a call says otherwise: on the
        /// device when `None`.
        #[uniffi(default = None)]
        pub proving: Option<Proving>,
        /// The prover `Proving.Remote` asks, through the transport.
        #[uniffi(default = None)]
        pub prover_url: Option<String>,
        /// Require attestation even for a loopback prover.
        #[uniffi(default = None)]
        pub require_prover_tee: Option<bool>,
        /// A trusted static policy, as JSON; not with `prover_tee_network`.
        #[uniffi(default = None)]
        pub prover_tee_policy: Option<String>,
        /// Fetch and verify this network's signed policy with the SDK's
        /// pinned signers.
        #[uniffi(default = None)]
        pub prover_tee_network: Option<ProverTeeNetwork>,
        /// Download that signed policy from this HTTPS URL instead.
        #[uniffi(default = None)]
        pub prover_tee_policy_url: Option<String>,
        /// Refuse queue fallback and status polling for remote proofs.
        #[uniffi(default = None)]
        pub prover_sync_only: Option<bool>,
        /// The most notes a spend takes, 1 to 40; 40 when `None`.
        #[uniffi(default = None)]
        pub max_spend_inputs: Option<u32>,
        /// For how long a spend may take its notes from the last read
        /// instead of reading the indexer again; `None` reads every time.
        #[uniffi(default = None)]
        pub reuse_notes_ms: Option<u64>,
        /// The SPL mints the wallet holds; `None` holds every mint the
        /// shielded pool registered.
        #[uniffi(default = None)]
        pub mints: Option<Vec<MintConfig>>,
        /// Default total priority fee per transaction, in lamports.
        #[uniffi(default = None)]
        pub priority_fee_lamports: Option<u64>,
    }
}

mirror_record! {
    /// The wallet's derived keys, for the application's secure storage: they
    /// open the wallet with `SprWallet.openWithKeys`, without a derivation
    /// signature. They cannot move funds, but they show the wallet's balances
    /// and history and link its spends.
    #[derive(Clone, PartialEq, Eq, uniffi::Record)]
    pub struct WalletKeys {
        /// 32 bytes, the clamped X25519 secret.
        pub viewing_private_key: Vec<u8>,
        /// 33 bytes, `0x04` and the X25519 u-coordinate.
        pub viewing_public_key: Vec<u8>,
        /// 31 bytes.
        pub nullifier_private_key: Vec<u8>,
        /// 32 bytes, the Poseidon hash of the private key.
        pub nullifier_public_key: Vec<u8>,
    }
}

mirror_enum! {
    /// Whether the user registry publishes this wallet's shielded address.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
    pub enum RegistrationStatus {
        /// No record: others cannot pay this account privately yet.
        NotRegistered,
        /// The record holds this wallet's keys.
        Registered,
        /// The record holds other keys; payments go to those, not here.
        Conflict,
    }
}

mirror_enum! {
    /// One output of a spend, in the spend's asset.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
    pub enum Output {
        /// A private note for a registered wallet. The amount is hidden; the
        /// note is tagged with the recipient's Solana address on chain.
        Private { recipient: String, amount: u64 },
        /// Public funds to a Solana account, tokens to its associated token
        /// account. Recipient and amount are public.
        Public { recipient: String, amount: u64 },
    }
}

mirror_enum! {
    /// What a prepared transaction does, to show the user before signing.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
    pub enum Operation {
        /// Publishes the wallet's shielded address so others can pay it.
        Registration,
        /// Moves public funds into the private balance.
        /// `creates_spl_interface` when it is the mint's first deposit into
        /// the pool, whose registry entry and vault this account then pays.
        Deposit { mint: Option<String>, amount: u64, creates_spl_interface: bool },
        /// Spends private funds of one asset to `outputs`, in order.
        /// `created_token_accounts` are the public token recipients the
        /// transaction creates a token account for, at the fee payer's cost.
        Spend { mint: Option<String>, outputs: Vec<Output>, created_token_accounts: Vec<String> },
        /// Turns merges of this account's notes on or off.
        Merging { enabled: bool },
        /// Combines notes of one asset, `amount` in total, into one.
        Merge { mint: Option<String>, amount: u64 },
        /// A transaction the application composed itself.
        Custom { programs: Vec<String> },
    }
}

mirror_record! {
    /// One output slot of a prepared spend, in proof order, padding included.
    /// Recompute its commitment and compare it with the message's before
    /// signing. Do not log this.
    #[derive(Clone, PartialEq, Eq, uniffi::Record)]
    pub struct OutputOpening {
        /// 34 bytes: scheme, 32-byte key, zero padding. Absent for a dummy.
        pub owner_signing_key: Option<Vec<u8>>,
        /// Owner nullifier public key. Absent for a dummy.
        pub nullifier_key: Option<Vec<u8>>,
        pub mint: Option<String>,
        pub amount: u64,
        /// Final 32-byte big-endian output blinding.
        pub blinding: Vec<u8>,
        pub tree_id: u16,
        pub data_hash: Option<Vec<u8>>,
        pub ring_data_hash: Option<Vec<u8>>,
        pub ring_program_id: Option<String>,
        /// Compact padding is not written into the transaction.
        pub compact: bool,
    }
}

mirror_record! {
    /// A sponsor's terms for a cached merge: the sponsor pays and writes the
    /// cache, so the merge needs only its signature.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct CacheTarget {
        pub sponsor: String,
        pub nonce: u64,
        pub tree_id: u16,
        pub expires_at: i64,
        pub slot: u8,
        pub max_priority_fee_lamports: u64,
        pub compute_unit_limit: u32,
    }
}

mirror_record! {
    /// The most one spend of up to `outputs` outputs, change included, can
    /// take now without a merge.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct SpendLimit {
        pub outputs: u64,
        pub amount: u64,
    }
}

mirror_record! {
    /// A spendable private balance.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct TokenBalance {
        pub mint: Option<String>,
        /// What the indexer has confirmed for this wallet, `reserved` included.
        pub amount: u64,
        /// How many spendable notes the amount is in.
        pub notes: u64,
        /// The part of `amount` in notes this wallet's prepared spends hold.
        pub reserved: u64,
        /// One entry per proof width (2, 4, 8 and 16 outputs), ascending.
        pub limits: Vec<SpendLimit>,
    }
}

mirror_record! {
    /// Assets of wallet notes that could not be resolved after refreshing the
    /// pool's registrations. Their notes are left out of balances and
    /// activity: show the known balances and mark the portfolio incomplete.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct UnresolvedAssets {
        pub asset_ids: Vec<u64>,
        pub mints: Vec<String>,
    }
}

mirror_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
    pub enum ActivityKind {
        Deposit,
        Received,
        Sent,
        Withdrawal,
        SelfTransfer,
    }
}

mirror_record! {
    /// One row of the wallet's history.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct ActivityEntry {
        pub kind: ActivityKind,
        pub mint: Option<String>,
        pub amount: u64,
        pub signature: String,
        pub slot: u64,
        pub block_time: Option<i64>,
        /// The Solana addresses a send's private outputs are tagged with, and
        /// a withdrawal's recipients.
        pub recipients: Vec<String>,
        pub index: u64,
    }
}

mirror_record! {
    /// The private balances, one per asset held, and the history, newest
    /// first, from one read.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct WalletOverview {
        pub balances: Vec<TokenBalance>,
        pub activity: Vec<ActivityEntry>,
        pub unresolved_assets: UnresolvedAssets,
    }
}

mirror_record! {
    /// An unreserved, nonzero note from a confirmed indexer scan.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct SpendableNote {
        /// The published commitment as 64 lowercase hex characters.
        pub id: String,
        pub mint: Option<String>,
        pub amount: u64,
        pub tree_id: u16,
        /// Merges take plain notes only.
        pub mergeable: bool,
    }
}

mirror_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
    pub enum TransactionLookupStatus {
        Ready,
        PendingIndexing,
        NotFound,
        /// An unsupported spend or missing metadata: not an empty result.
        Incomplete,
    }
}

mirror_record! {
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct TransactionOutput {
        pub recipient: String,
        pub mint: Option<String>,
        pub amount: u64,
        pub is_public: bool,
    }
}

mirror_record! {
    /// What one transaction did for this wallet, read by its signature.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct TransactionLookup {
        pub status: TransactionLookupStatus,
        pub entries: Vec<ActivityEntry>,
        pub outputs: Vec<TransactionOutput>,
        pub slot: Option<u64>,
        pub block_time: Option<i64>,
        pub fee: Option<u64>,
        pub indexed_slot: u64,
    }
}

mirror_record! {
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct ProvingKeyStatus {
        pub name: String,
        pub size: u64,
        pub downloaded: u64,
    }
}

mirror_record! {
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct ProvingKeyProgress {
        pub name: String,
        pub key_downloaded: u64,
        pub key_size: u64,
        pub keys_done: u32,
        pub keys_total: u32,
        pub downloaded: u64,
        pub total: u64,
    }
}

mirror_record! {
    /// A proof of a `/prove` request through the wallet's key store, and
    /// where its time went, in milliseconds.
    #[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
    pub struct ProvedRequest {
        pub proof_json: String,
        pub key: String,
        pub downloaded_bytes: u64,
        pub download_ms: u64,
        pub load_ms: u64,
        pub witness_ms: u64,
        pub prove_ms: u64,
        pub verify_ms: u64,
        pub total_ms: u64,
    }
}

mirror_record! {
    /// A proof by a `LocalProver` and where its time went, in milliseconds.
    #[derive(Clone, Debug, uniffi::Record)]
    pub struct LocalProofResult {
        pub proof_json: String,
        pub verified: bool,
        pub inputs: u32,
        pub outputs: u32,
        pub proof_ms: u64,
        pub witness_ms: u64,
        pub verify_ms: u64,
        pub total_ms: u64,
    }
}

mirror_record! {
    /// One HTTP request of the wallet, for the application's transport.
    #[derive(Clone, PartialEq, Eq, uniffi::Record)]
    pub struct TransportRequest {
        /// `POST` for Solana RPC and indexer calls and proof requests, `GET`
        /// for proving keys and the status of a queued proof.
        pub method: String,
        pub url: String,
        pub headers: HashMap<String, String>,
        /// Empty for a `GET`. A proof request's body is the transaction's
        /// witness, the wallet's nullifier secret included: do not log it.
        pub body: Vec<u8>,
        /// The most bytes the response body may hold.
        pub max_response_bytes: Option<u32>,
        /// The caller's bound on the request, when it has one.
        pub timeout_ms: Option<u32>,
        /// For a proving-key download: the file to write the body to as it
        /// arrives. The response then carries no body.
        pub download_path: Option<String>,
    }
}

mirror_record! {
    /// The server's response, whatever its status.
    #[derive(Clone, PartialEq, Eq, uniffi::Record)]
    pub struct TransportResponse {
        pub status: u16,
        /// The response's headers as they arrived: a prover inside a TEE says
        /// in them that its body is encrypted.
        pub headers: HashMap<String, String>,
        pub body: Vec<u8>,
    }
}
