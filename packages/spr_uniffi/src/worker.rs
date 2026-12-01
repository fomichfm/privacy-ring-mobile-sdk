//! Every wallet call runs on a thread of its own.
//!
//! The wallet crate's calls block: they read the indexer, decrypt notes and
//! prove, for seconds at a time, and they wait for the application's
//! transport to answer each request. The bindings export them as `async`
//! (`async` in Swift, `suspend` in Kotlin) and run the blocking call here, so
//! the caller's thread, a UI thread included, is never held, and the
//! application can answer the transport on any thread it likes without
//! deadlocking against the wallet.

use futures_channel::oneshot;

use crate::{error::WalletError, mirror::Mirror};

/// Runs `work` on a new thread and resolves with what it returned. A panic
/// in `work` is reported as [`WalletError::Client`], never propagated into
/// the application.
pub(crate) async fn run<T, F>(work: F) -> Result<T, WalletError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, spr_mobile::WalletError> + Send + 'static,
{
    let (done, result) = oneshot::channel();
    std::thread::Builder::new()
        .name("spr-wallet".into())
        .spawn(move || {
            // The receiver is gone when the application dropped the call.
            let _ = done.send(work());
        })
        .map_err(|failure| WalletError::Client {
            message: format!("could not start a wallet thread: {failure}"),
        })?;
    match result.await {
        Ok(outcome) => outcome.map_err(Mirror::mirror),
        Err(oneshot::Canceled) => Err(WalletError::Client {
            message: "the wallet call stopped unexpectedly".into(),
        }),
    }
}
