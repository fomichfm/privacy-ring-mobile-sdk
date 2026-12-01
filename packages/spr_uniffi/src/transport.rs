//! The application's HTTP transport: the wallet opens no connection itself.

use std::sync::Arc;

use spr_mobile::{TransportFailure, TransportOutcome};

use crate::{
    mirror::Mirror,
    types::{TransportRequest, TransportResponse},
};

/// Why the application's transport has no response.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
pub enum TransportError {
    /// `status` is the response's status when it arrived and its body could
    /// not be read. The server then got the request and may have acted on
    /// it, so the wallet does not send it again: a prover would prove the
    /// spend twice. Leave it `None` when no response arrived at all.
    ///
    /// `reason` ends up in `WalletError.Client`'s message, which the
    /// application may log. The wallet masks `api-key=` values in it and
    /// nothing else: do not put the URL, a token or a header in it.
    Failed { reason: String, status: Option<u16> },
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let TransportError::Failed { reason, .. } = self;
        formatter.write_str(reason)
    }
}

impl std::error::Error for TransportError {}

/// Whatever else the application's `send` throws is a failure without a
/// response.
impl From<uniffi::UnexpectedUniFFICallbackError> for TransportError {
    fn from(failure: uniffi::UnexpectedUniFFICallbackError) -> Self {
        TransportError::Failed {
            reason: failure.reason,
            status: None,
        }
    }
}

/// Sends the wallet's requests: Solana RPC and indexer calls, proof requests
/// and proving-key downloads. The application implements it over its own
/// HTTP client (`URLSession`, OkHttp), which is where it adds its API key,
/// its certificate pinning and its proxy.
///
/// Return the server's response whatever its status; throw
/// [`TransportError`] only when there is none. The wallet waits for the
/// answer on a thread of its own, so `send` may run anywhere, and must not
/// call the wallet.
///
/// `send` must always end. The wallet waits for it without a limit of its
/// own, holding its place in the wallet's queue: a `send` that never returns
/// stops every later call and keeps `discard` from finishing. Bound each
/// request yourself, by `timeout_ms` when the request has one and by your
/// own limit when it has none (Solana RPC and indexer calls have none).
///
/// Throw [`TransportError`] itself. Anything else is caught and becomes a
/// failure whose reason is that error's description, which for a networking
/// error can hold the URL, API key included.
///
/// This binding checks no URL: a plaintext `http://` endpoint is passed to
/// `send` as it is (the Flutter package's own transport refuses one).
#[uniffi::export(with_foreign)]
#[async_trait::async_trait]
pub trait SprTransport: Send + Sync {
    async fn send(&self, request: TransportRequest) -> Result<TransportResponse, TransportError>;
}

/// The wallet crate's transport over the application's.
pub(crate) fn wallet_transport(transport: Arc<dyn SprTransport>) -> spr_mobile::Transport {
    spr_mobile::Transport::new(move |request| {
        let transport = Arc::clone(&transport);
        Box::pin(async move {
            match transport.send(request.mirror()).await {
                Ok(response) => TransportOutcome {
                    response: Some(response.mirror()),
                    failure: None,
                },
                Err(TransportError::Failed { reason, status }) => TransportOutcome {
                    response: None,
                    failure: Some(TransportFailure {
                        message: reason,
                        status,
                    }),
                },
            }
        })
    })
}
