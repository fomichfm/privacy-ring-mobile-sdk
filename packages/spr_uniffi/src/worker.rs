//! Every wallet call runs on a thread of its own.
//!
//! The wallet crate's calls block: they read the indexer, decrypt notes and
//! prove, for seconds at a time, and they wait for the application's
//! transport to answer each request. The bindings export them as `async`
//! (`async` in Swift, `suspend` in Kotlin) and run the blocking call here, so
//! the caller's thread, a UI thread included, is never held, and the
//! application can answer the transport on any thread it likes without
//! deadlocking against the wallet.
//!
//! A call cannot be stopped once it has started. When the application stops
//! waiting for one (a cancelled Kotlin coroutine frees the Rust future;
//! Swift's generated `await` runs to the end regardless), the work still
//! finishes here and its answer has nobody to go to: [`run_or`] hands it to a
//! hook instead of dropping it.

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
    run_or(work, drop).await
}

/// As [`run`], for a call whose answer must not be lost: when the application
/// stopped waiting, `undelivered` gets the answer, on the call's thread, once
/// `work` has returned.
pub(crate) async fn run_or<T, F, U>(work: F, undelivered: U) -> Result<T, WalletError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, spr_mobile::WalletError> + Send + 'static,
    U: FnOnce(T) + Send + 'static,
{
    let (done, result) = oneshot::channel();
    std::thread::Builder::new()
        .name("spr-wallet".into())
        .spawn(move || {
            // The receiver is gone when the application dropped the call.
            if let Err(Ok(answer)) = done.send(work()) {
                undelivered(answer);
            }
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

#[cfg(test)]
mod tests {
    use std::{
        future::Future,
        pin::pin,
        sync::mpsc,
        task::{Context, Poll, Waker},
        time::Duration,
    };

    use super::*;

    #[test]
    fn an_answer_nobody_waits_for_goes_to_the_hook() {
        let (start, started) = mpsc::channel::<()>();
        let (kept, undelivered) = mpsc::channel();
        {
            let mut call = pin!(run_or(
                move || {
                    started.recv().unwrap();
                    Ok(7)
                },
                move |answer| kept.send(answer).unwrap(),
            ));
            assert!(matches!(
                call.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Pending
            ));
            // The application gives up here: the future is dropped.
        }
        start.send(()).unwrap();
        assert_eq!(undelivered.recv_timeout(Duration::from_secs(5)), Ok(7));
    }

    #[test]
    fn a_failure_nobody_waits_for_is_dropped() {
        let (kept, undelivered) = mpsc::channel::<u8>();
        {
            let mut call = pin!(run_or(
                || Err(spr_mobile::WalletError::AmountZero),
                move |answer| kept.send(answer).unwrap(),
            ));
            let _ = call.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        }
        // The hook's sender is dropped unused once the thread ends.
        assert!(undelivered.recv_timeout(Duration::from_secs(5)).is_err());
    }

    #[test]
    fn a_panic_in_the_call_is_a_failure_of_the_call() {
        let outcome = futures_executor::block_on(run::<u8, _>(|| panic!("in the wallet")));
        assert!(matches!(outcome, Err(WalletError::Client { .. })));
    }
}
