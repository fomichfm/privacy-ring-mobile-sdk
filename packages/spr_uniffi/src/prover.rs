//! Proving on the device: the wallet's key store, and a key the application
//! loads itself.

use std::sync::Arc;

use crate::{
    error::WalletError,
    mirror::Mirror,
    types::{LocalProofResult, ProvedRequest, ProvingKeyProgress, ProvingKeyStatus},
    worker,
};

/// What a [`ProvingKeyListener`] threw.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
pub enum ListenerError {
    Failed { reason: String },
}

impl std::fmt::Display for ListenerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ListenerError::Failed { reason } = self;
        formatter.write_str(reason)
    }
}

impl std::error::Error for ListenerError {}

/// Whatever the application's `onProgress` throws arrives as this, instead
/// of ending the download's thread.
impl From<uniffi::UnexpectedUniFFICallbackError> for ListenerError {
    fn from(failure: uniffi::UnexpectedUniFFICallbackError) -> Self {
        ListenerError::Failed {
            reason: failure.reason,
        }
    }
}

/// Hears how a proving-key download is going.
#[uniffi::export(with_foreign)]
pub trait ProvingKeyListener: Send + Sync {
    /// Called from the download's thread after each part. Return `false` to
    /// stop the download; the parts already on the device are kept. A
    /// listener that throws stops it the same way.
    fn on_progress(&self, progress: ProvingKeyProgress) -> Result<bool, ListenerError>;
}

/// The proving keys a wallet proves with on the device. Its calls run beside
/// the wallet's own and outlive it. While this handle lives the key the
/// wallet last proved with stays loaded, also after `SprWallet.discard`:
/// drop the handle (Kotlin: `close()` it) to let it go.
#[derive(uniffi::Object)]
pub struct ProvingKeys {
    inner: Arc<spr_mobile::ProvingKeys>,
}

impl ProvingKeys {
    pub(crate) fn new(inner: spr_mobile::ProvingKeys) -> Arc<Self> {
        Arc::new(Self {
            inner: Arc::new(inner),
        })
    }
}

#[uniffi::export]
impl ProvingKeys {
    /// Every pinned key, with how much of it is on the device.
    pub async fn status(&self) -> Result<Vec<ProvingKeyStatus>, WalletError> {
        let keys = Arc::clone(&self.inner);
        worker::run(move || Ok(keys.status().mirror())).await
    }

    /// The keys that spends of up to `max_inputs` notes to each of `outputs`
    /// output counts, and merges of up to `max_merge_inputs` notes, prove
    /// with: their names, smallest first.
    pub async fn needed(
        &self,
        max_inputs: u32,
        outputs: Vec<u32>,
        max_merge_inputs: u32,
    ) -> Result<Vec<String>, WalletError> {
        let keys = Arc::clone(&self.inner);
        worker::run(move || keys.needed(max_inputs, outputs, max_merge_inputs)).await
    }

    /// Download the keys `names` that are not on the device yet. Resolves
    /// `false` when `listener` stopped it.
    #[uniffi::method(default(listener = None))]
    pub async fn prefetch(
        &self,
        names: Vec<String>,
        listener: Option<Arc<dyn ProvingKeyListener>>,
    ) -> Result<bool, WalletError> {
        let keys = Arc::clone(&self.inner);
        worker::run(move || {
            keys.prefetch(names, move |progress| {
                let listener = listener.clone();
                Box::pin(async move {
                    listener.is_none_or(|listener| {
                        listener.on_progress(progress.mirror()).unwrap_or(false)
                    })
                })
            })
        })
        .await
    }

    /// Delete the downloaded keys.
    pub async fn clear(&self) -> Result<(), WalletError> {
        let keys = Arc::clone(&self.inner);
        worker::run(move || keys.clear()).await
    }

    /// Prove `request_json`, a Zolana `/prove` request, with the pinned key
    /// `key_name`, downloading it first when it is not on the device.
    pub async fn prove(
        &self,
        key_name: String,
        request_json: String,
    ) -> Result<ProvedRequest, WalletError> {
        let keys = Arc::clone(&self.inner);
        worker::run(move || keys.prove(key_name, request_json).map(Mirror::mirror)).await
    }
}

/// A proving key the application loaded from a file, to prove structured
/// Zolana `/prove` requests with on the device, such as for a benchmark. One
/// key is loaded at a time: while this one is, the wallet's own proofs fail
/// with `WalletError.ProverBusy`, so release it before the wallet proves.
#[derive(uniffi::Object)]
pub struct LocalProver {
    inner: Arc<spr_mobile::LocalProver>,
}

#[uniffi::export]
impl LocalProver {
    /// Load the key at `key_path`. Fails with `ProverBusy` while another key
    /// is loaded or proving.
    #[uniffi::constructor]
    pub async fn load(key_path: String) -> Result<Arc<Self>, WalletError> {
        worker::run(move || spr_mobile::LocalProver::load(key_path))
            .await
            .map(|inner| {
                Arc::new(Self {
                    inner: Arc::new(inner),
                })
            })
    }

    /// How long loading the key took, in milliseconds.
    pub fn load_ms(&self) -> u64 {
        self.inner.load_ms()
    }

    /// Prove `request_json`; the proof is verified. One proof at a time.
    pub async fn prove(&self, request_json: String) -> Result<LocalProofResult, WalletError> {
        let prover = Arc::clone(&self.inner);
        worker::run(move || prover.prove(request_json).map(Mirror::mirror)).await
    }

    /// Release the key, after the proof in progress, which then fails with
    /// `ProverClosed`. Later proofs fail the same way.
    pub async fn release(&self) {
        let prover = Arc::clone(&self.inner);
        let _ = worker::run(move || {
            prover.close();
            Ok(())
        })
        .await;
    }
}
