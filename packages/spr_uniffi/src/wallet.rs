//! The private wallet, and the transactions it prepares.

use std::sync::{Arc, PoisonError, RwLock};

use spr_mobile::MobileWallet;

use crate::{
    error::WalletError,
    mirror::Mirror,
    prover::ProvingKeys,
    transport::{wallet_transport, SprTransport},
    types::{
        ActivityEntry, CacheTarget, Operation, Output, OutputOpening, Proving, RegistrationStatus,
        SpendableNote, TokenBalance, TransactionLookup, WalletConfig, WalletKeys, WalletOverview,
    },
    worker,
};

/// A transaction the wallet built and, where needed, proved, awaiting
/// signatures: each of `signers` signs `message` with Ed25519, in order.
/// `operation` and `feePayer` are what to show the user before signing.
#[derive(uniffi::Object)]
pub struct PreparedTransaction {
    pub(crate) inner: spr_mobile::PreparedTransaction,
}

impl PreparedTransaction {
    fn new(inner: spr_mobile::PreparedTransaction) -> Arc<Self> {
        Arc::new(Self { inner })
    }
}

#[uniffi::export]
impl PreparedTransaction {
    /// What it does, to show the user before signing.
    pub fn operation(&self) -> Operation {
        self.inner.operation().mirror()
    }

    /// Who pays the network fee: the first of `signers`.
    pub fn fee_payer(&self) -> String {
        self.inner.fee_payer()
    }

    /// The last block height its blockhash lets it land at.
    pub fn last_valid_block_height(&self) -> u64 {
        self.inner.last_valid_block_height()
    }

    /// The serialized v1 Solana message the signers sign.
    pub fn message(&self) -> Vec<u8> {
        self.inner.message()
    }

    /// The whole-transaction priority fee in the message, in lamports.
    pub fn priority_fee_lamports(&self) -> u64 {
        self.inner.priority_fee_lamports()
    }

    /// The accounts that sign, base58, in signature order; the fee payer
    /// first, and its signature is the transaction signature.
    pub fn signers(&self) -> Vec<String> {
        self.inner.signers()
    }

    /// The output a cached merge predicts, for the spend that follows it.
    pub fn cached_output(&self) -> Option<Arc<CachedOutput>> {
        self.inner
            .cached_output()
            .map(|inner| Arc::new(CachedOutput { inner }))
    }

    /// The output openings of a spend, in proof order, change and padding
    /// included; empty for any other transaction. Do not log them.
    pub fn outputs(&self) -> Vec<OutputOpening> {
        self.inner.outputs().mirror()
    }
}

/// The output a cached merge predicts. The wallet derives it; the
/// application cannot change its amount or blinding. Export its prepared
/// transaction for restart recovery, and never log that snapshot.
#[derive(uniffi::Object)]
pub struct CachedOutput {
    inner: spr_mobile::CachedOutput,
}

#[uniffi::export]
impl CachedOutput {
    pub fn target(&self) -> CacheTarget {
        self.inner.target().mirror()
    }

    pub fn amount(&self) -> u64 {
        self.inner.amount()
    }

    pub fn commitment(&self) -> Vec<u8> {
        self.inner.commitment()
    }

    pub fn mint(&self) -> Option<String> {
        self.inner.mint()
    }
}

fn cached(outputs: Vec<Arc<CachedOutput>>) -> Vec<spr_mobile::CachedOutput> {
    outputs.iter().map(|output| output.inner.copy()).collect()
}

/// A private wallet for SOL and SPL tokens whose Solana key never enters
/// this library. The application's signer signs two kinds of bytes: once,
/// the message from `derivationMessage` (its signature seeds the wallet's
/// nullifier and viewing keys, which stay in this process), and then each
/// prepared transaction's `message`.
///
/// The wallet keeps no chain state between calls: balances, spends and
/// history read the wallet's notes from the indexer when they run. Every
/// call is `async` and runs on a thread of the library's own. Calls that
/// read notes or prepare a deposit, a spend or a merge run one at a time;
/// the others run beside each other.
#[derive(uniffi::Object)]
pub struct SprWallet {
    inner: Arc<RwLock<Option<MobileWallet>>>,
}

impl SprWallet {
    fn opened(wallet: MobileWallet) -> Arc<Self> {
        Arc::new(Self {
            inner: Arc::new(RwLock::new(Some(wallet))),
        })
    }

    /// A call that shares the wallet with other calls.
    async fn shared<T, F>(&self, call: F) -> Result<T, WalletError>
    where
        T: Send + 'static,
        F: FnOnce(&MobileWallet) -> Result<T, spr_mobile::WalletError> + Send + 'static,
    {
        let inner = Arc::clone(&self.inner);
        worker::run(move || {
            let wallet = inner.read().unwrap_or_else(PoisonError::into_inner);
            call(
                wallet
                    .as_ref()
                    .ok_or(spr_mobile::WalletError::WalletClosed)?,
            )
        })
        .await
    }

    /// A call that has the wallet to itself.
    async fn exclusive<T, F>(&self, call: F) -> Result<T, WalletError>
    where
        T: Send + 'static,
        F: FnOnce(&mut MobileWallet) -> Result<T, spr_mobile::WalletError> + Send + 'static,
    {
        let inner = Arc::clone(&self.inner);
        worker::run(move || {
            let mut wallet = inner.write().unwrap_or_else(PoisonError::into_inner);
            call(
                wallet
                    .as_mut()
                    .ok_or(spr_mobile::WalletError::WalletClosed)?,
            )
        })
        .await
    }
}

#[uniffi::export]
impl SprWallet {
    /// Open the wallet of `solana_pubkey` from its signature over
    /// `derivationMessage(solana_pubkey)`. Every request of the wallet goes
    /// through `transport`.
    #[uniffi::constructor]
    pub async fn open(
        config: WalletConfig,
        solana_pubkey: String,
        derivation_signature: Vec<u8>,
        transport: Arc<dyn SprTransport>,
    ) -> Result<Arc<Self>, WalletError> {
        worker::run(move || {
            MobileWallet::open(
                config.mirror(),
                solana_pubkey,
                derivation_signature,
                wallet_transport(transport),
            )
        })
        .await
        .map(Self::opened)
    }

    /// Open the wallet of `solana_pubkey` from keys `exportKeys` returned,
    /// without a derivation signature.
    #[uniffi::constructor]
    pub async fn open_with_keys(
        config: WalletConfig,
        solana_pubkey: String,
        keys: WalletKeys,
        transport: Arc<dyn SprTransport>,
    ) -> Result<Arc<Self>, WalletError> {
        worker::run(move || {
            MobileWallet::open_with_keys(
                config.mirror(),
                solana_pubkey,
                keys.mirror(),
                wallet_transport(transport),
            )
        })
        .await
        .map(Self::opened)
    }

    /// Drop the wallet and its keys once the calls in progress have ended.
    /// Later calls fail with `WalletError.WalletClosed`. Prepared
    /// transactions and the proving keys' handle outlive it.
    ///
    /// Not named `close`: a generated Kotlin object already has one, which
    /// frees its handle.
    pub async fn discard(&self) {
        let inner = Arc::clone(&self.inner);
        let _ = worker::run(move || {
            inner.write().unwrap_or_else(PoisonError::into_inner).take();
            Ok(())
        })
        .await;
    }

    /// This wallet's shielded address, base58: what a sender needs to pay it
    /// privately without a registry lookup.
    pub async fn shielded_address(&self) -> Result<String, WalletError> {
        self.shared(|wallet| Ok(wallet.shielded_address())).await
    }

    /// The wallet's derived keys, for the application's secure storage.
    pub async fn export_keys(&self) -> Result<WalletKeys, WalletError> {
        self.shared(|wallet| Ok(wallet.export_keys().mirror()))
            .await
    }

    /// The proving keys this wallet proves with on the device.
    pub async fn proving_keys(&self) -> Result<Arc<ProvingKeys>, WalletError> {
        self.shared(|wallet| Ok(ProvingKeys::new(wallet.proving_keys())))
            .await
    }

    /// Whether the user registry publishes this wallet's shielded address.
    pub async fn registration_status(&self) -> Result<RegistrationStatus, WalletError> {
        self.shared(|wallet| wallet.registration_status().map(Mirror::mirror))
            .await
    }

    /// The registration of this wallet's shielded address; `None` when the
    /// registry already holds it. With `enable_merging`, a new registration
    /// also turns merging on in the same message.
    #[uniffi::method(default(priority_fee_lamports = None, enable_merging = None))]
    pub async fn prepare_registration(
        &self,
        priority_fee_lamports: Option<u64>,
        enable_merging: Option<bool>,
    ) -> Result<Option<Arc<PreparedTransaction>>, WalletError> {
        self.shared(move |wallet| {
            wallet
                .prepare_registration(priority_fee_lamports, enable_merging)
                .map(|prepared| prepared.map(PreparedTransaction::new))
        })
        .await
    }

    /// Whether this account's user record lets merges of its notes run.
    pub async fn merging_enabled(&self) -> Result<bool, WalletError> {
        self.shared(|wallet| wallet.merging_enabled()).await
    }

    /// Turn merges of this account's notes on or off; `None` when the record
    /// already says so.
    #[uniffi::method(default(priority_fee_lamports = None))]
    pub async fn prepare_merging(
        &self,
        enabled: bool,
        priority_fee_lamports: Option<u64>,
    ) -> Result<Option<Arc<PreparedTransaction>>, WalletError> {
        self.shared(move |wallet| {
            wallet
                .prepare_merging(enabled, priority_fee_lamports)
                .map(|prepared| prepared.map(PreparedTransaction::new))
        })
        .await
    }

    /// Deposit public SOL (`mint` `None`) or tokens from this account into
    /// its own private balance. Deposits carry no proof.
    #[uniffi::method(default(mint = None, priority_fee_lamports = None))]
    pub async fn prepare_deposit(
        &self,
        amount: u64,
        mint: Option<String>,
        priority_fee_lamports: Option<u64>,
    ) -> Result<Arc<PreparedTransaction>, WalletError> {
        self.exclusive(move |wallet| {
            wallet
                .prepare_deposit(mint, amount, priority_fee_lamports)
                .map(PreparedTransaction::new)
        })
        .await
    }

    /// Build and prove a spend of `mint` (SOL for `None`) to `outputs`, in
    /// one transaction. `fee_payer` pays the network fee, this account when
    /// `None`; the proof binds it, and another fee payer signs first.
    /// `proving` says where it is proved, `WalletConfig.proving` when `None`.
    #[uniffi::method(default(mint = None, fee_payer = None, proving = None, priority_fee_lamports = None))]
    pub async fn prepare_spend(
        &self,
        outputs: Vec<Output>,
        mint: Option<String>,
        fee_payer: Option<String>,
        proving: Option<Proving>,
        priority_fee_lamports: Option<u64>,
    ) -> Result<Arc<PreparedTransaction>, WalletError> {
        self.exclusive(move |wallet| {
            wallet
                .prepare_spend(
                    outputs.mirror(),
                    mint,
                    fee_payer,
                    proving.mirror(),
                    priority_fee_lamports,
                )
                .map(PreparedTransaction::new)
        })
        .await
    }

    /// Build and prove a merge of the smallest notes of `mint` on one tree
    /// into one: at most `max_inputs` of them, 24 when `None`. The merge
    /// needs no signature of this account: `fee_payer` pays and signs alone.
    #[uniffi::method(default(mint = None, max_inputs = None, fee_payer = None, proving = None, priority_fee_lamports = None))]
    pub async fn prepare_merge(
        &self,
        mint: Option<String>,
        max_inputs: Option<u32>,
        fee_payer: Option<String>,
        proving: Option<Proving>,
        priority_fee_lamports: Option<u64>,
    ) -> Result<Arc<PreparedTransaction>, WalletError> {
        self.exclusive(move |wallet| {
            wallet
                .prepare_merge(
                    mint,
                    max_inputs,
                    fee_payer,
                    proving.mirror(),
                    priority_fee_lamports,
                )
                .map(PreparedTransaction::new)
        })
        .await
    }

    /// Build an unsigned cache creation and merge for a sponsor's `target`.
    /// With `input_ids`, exactly those notes in that order; then `mint` and
    /// `max_inputs` are refused.
    #[uniffi::method(default(mint = None, max_inputs = None, proving = None, priority_fee_lamports = None, input_ids = None))]
    pub async fn prepare_cached_merge(
        &self,
        target: CacheTarget,
        mint: Option<String>,
        max_inputs: Option<u32>,
        proving: Option<Proving>,
        priority_fee_lamports: Option<u64>,
        input_ids: Option<Vec<String>>,
    ) -> Result<Arc<PreparedTransaction>, WalletError> {
        self.exclusive(move |wallet| {
            wallet
                .prepare_cached_merge(
                    target.mirror(),
                    mint,
                    max_inputs,
                    proving.mirror(),
                    priority_fee_lamports,
                    input_ids,
                )
                .map(PreparedTransaction::new)
        })
        .await
    }

    /// Spend only these cache outputs; no tree inputs are added.
    #[uniffi::method(default(mint = None, fee_payer = None, priority_fee_lamports = None))]
    pub async fn prepare_cached_spend(
        &self,
        outputs: Vec<Output>,
        cached_inputs: Vec<Arc<CachedOutput>>,
        mint: Option<String>,
        fee_payer: Option<String>,
        priority_fee_lamports: Option<u64>,
    ) -> Result<Arc<PreparedTransaction>, WalletError> {
        self.exclusive(move |wallet| {
            wallet
                .prepare_cached_spend(
                    outputs.mirror(),
                    cached(cached_inputs),
                    mint,
                    fee_payer,
                    priority_fee_lamports,
                )
                .map(PreparedTransaction::new)
        })
        .await
    }

    /// Check the cache accounts of `outputs` on chain: owner, layout, run
    /// metadata and every expected commitment.
    pub async fn verify_cached_outputs(
        &self,
        outputs: Vec<Arc<CachedOutput>>,
    ) -> Result<(), WalletError> {
        self.shared(move |wallet| wallet.verify_cached_outputs(cached(outputs)))
            .await
    }

    /// Attach the signatures, send, and wait until the transaction is
    /// confirmed and indexed. `signatures` follows `pending.signers()`.
    /// Returns the transaction signature.
    pub async fn submit(
        &self,
        pending: Arc<PreparedTransaction>,
        signatures: Vec<Vec<u8>>,
    ) -> Result<String, WalletError> {
        self.shared(move |wallet| wallet.submit(&pending.inner, signatures))
            .await
    }

    /// Wait for a transaction the application sent itself, as `submit`
    /// waits. `signature` is the transaction signature, the fee payer's.
    pub async fn confirm(
        &self,
        pending: Arc<PreparedTransaction>,
        signature: String,
    ) -> Result<(), WalletError> {
        self.shared(move |wallet| wallet.confirm(&pending.inner, signature))
            .await
    }

    /// Recover a shielded-pool transaction by its signature, including after
    /// a restart. Missing history is `TransactionOutcomeUnknown`, never
    /// proof that it did not land.
    #[uniffi::method(default(last_valid_block_height = None))]
    pub async fn wait_for_transaction(
        &self,
        signature: String,
        last_valid_block_height: Option<u64>,
    ) -> Result<(), WalletError> {
        self.shared(move |wallet| wallet.wait_for_transaction(signature, last_valid_block_height))
            .await
    }

    /// Release the notes `pending` reserves, for a prepared spend that will
    /// not be sent.
    pub async fn release(&self, pending: Arc<PreparedTransaction>) -> Result<(), WalletError> {
        self.shared(move |wallet| {
            wallet.release(&pending.inner);
            Ok(())
        })
        .await
    }

    /// `pending` with a new blockhash and the same proof, for an approval
    /// that outlived its last valid block height.
    pub async fn refresh(
        &self,
        pending: Arc<PreparedTransaction>,
    ) -> Result<Arc<PreparedTransaction>, WalletError> {
        self.shared(move |wallet| wallet.refresh(&pending.inner).map(PreparedTransaction::new))
            .await
    }

    /// A wallet-authenticated snapshot of `pending`. It holds private
    /// amounts and blindings: store it securely.
    pub async fn export_prepared_transaction(
        &self,
        pending: Arc<PreparedTransaction>,
    ) -> Result<String, WalletError> {
        self.shared(move |wallet| wallet.export_prepared_transaction(&pending.inner))
            .await
    }

    /// Restore a snapshot before allowing new spends: its notes stay
    /// reserved until its outcome is settled or it is released.
    pub async fn restore_prepared_transaction(
        &self,
        snapshot: String,
    ) -> Result<Arc<PreparedTransaction>, WalletError> {
        self.shared(move |wallet| {
            wallet
                .restore_prepared_transaction(snapshot)
                .map(PreparedTransaction::new)
        })
        .await
    }

    /// Spendable private balances, read from the indexer now.
    pub async fn balances(&self) -> Result<Vec<TokenBalance>, WalletError> {
        self.exclusive(|wallet| wallet.balances().map(Mirror::mirror))
            .await
    }

    /// The balances and the history from one read.
    pub async fn overview(&self) -> Result<WalletOverview, WalletError> {
        self.exclusive(|wallet| wallet.overview().map(Mirror::mirror))
            .await
    }

    /// The spendable private balance of `mint`, SOL for `None`.
    #[uniffi::method(default(mint = None))]
    pub async fn private_balance(&self, mint: Option<String>) -> Result<u64, WalletError> {
        self.exclusive(move |wallet| wallet.private_balance(mint))
            .await
    }

    /// The wallet's history, newest first.
    pub async fn activity(&self) -> Result<Vec<ActivityEntry>, WalletError> {
        self.exclusive(|wallet| wallet.activity().map(Mirror::mirror))
            .await
    }

    /// The spendable notes, this wallet's reservations left out.
    pub async fn spendable_notes(&self) -> Result<Vec<SpendableNote>, WalletError> {
        self.exclusive(|wallet| wallet.spendable_notes().map(Mirror::mirror))
            .await
    }

    /// What the transaction `signature` did for this wallet, without a
    /// history scan.
    pub async fn transaction(&self, signature: String) -> Result<TransactionLookup, WalletError> {
        self.shared(move |wallet| wallet.transaction(signature).map(Mirror::mirror))
            .await
    }

    /// As `transaction`, with the output openings of the prepared spend, so
    /// an exact-balance send is read without input-note history.
    pub async fn transaction_with_prepared(
        &self,
        signature: String,
        pending: Arc<PreparedTransaction>,
    ) -> Result<TransactionLookup, WalletError> {
        self.shared(move |wallet| {
            wallet
                .transaction_with_prepared(signature, &pending.inner)
                .map(Mirror::mirror)
        })
        .await
    }
}
