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
