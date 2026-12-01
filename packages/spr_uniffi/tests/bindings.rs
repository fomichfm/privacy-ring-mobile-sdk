//! The bindings' own behaviour, driven from Rust as Swift and Kotlin drive
//! them: a transport the application implements, calls that run on the
//! library's threads, failures as data. What the wallet itself does is the
//! wallet crate's to test.

use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex},
    thread::ThreadId,
};

use futures_executor::block_on;
use solana_keypair::Keypair;
use solana_signer::Signer;
use spr_uniffi::{
    cache_address, default_proving_keys_url, derivation_message, poseidon_hash, sdk_version,
    CacheTarget, LocalProver, Operation, Output, RegistrationStatus, SprTransport, SprWallet,
    TransportError, TransportRequest, TransportResponse, WalletConfig, WalletError,
};

// As the Solana RPC client sends it: the URL it was given, normalized.
const RPC_URL: &str = "https://rpc.example/";

fn config() -> WalletConfig {
    WalletConfig {
        rpc_url: RPC_URL.to_string(),
        indexer_url: "https://indexer.example/v1/spr".to_string(),
        proving_key_dir: std::env::temp_dir().display().to_string(),
        proving_key_url: None,
        proving_key_catalog: None,
        proving: None,
        prover_url: None,
        require_prover_tee: None,
        prover_tee_policy: None,
        prover_tee_network: None,
        prover_tee_policy_url: None,
        prover_sync_only: None,
        max_spend_inputs: None,
        reuse_notes_ms: None,
        mints: None,
        priority_fee_lamports: None,
    }
}

/// What the application would implement over its HTTP client. Answers every
/// Solana JSON-RPC call with `result` (a blockhash to `getLatestBlockhash`),
/// or fails every request.
struct Transport {
    result: Option<serde_json::Value>,
    seen: Mutex<Vec<(String, String, String, ThreadId)>>,
    /// While closed, every request waits here before it is answered.
    held: (Mutex<bool>, Condvar),
}

impl Transport {
    fn answering(result: serde_json::Value) -> Arc<Self> {
        Arc::new(Self {
            result: Some(result),
            seen: Mutex::default(),
            held: (Mutex::new(false), Condvar::new()),
        })
    }

    fn failing() -> Arc<Self> {
        Arc::new(Self {
            result: None,
            seen: Mutex::default(),
            held: (Mutex::new(false), Condvar::new()),
        })
    }

    /// Answers nothing until [`Self::release`].
    fn holding(result: serde_json::Value) -> Arc<Self> {
        let transport = Self::answering(result);
        *transport.held.0.lock().unwrap() = true;
        transport
    }

    fn release(&self) {
        *self.held.0.lock().unwrap() = false;
        self.held.1.notify_all();
    }

    /// Blocks until `count` requests have arrived.
    fn wait_for_requests(&self, count: usize) {
        for _ in 0..500 {
            if self.seen.lock().unwrap().len() >= count {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the wallet never asked the transport");
    }

    /// The JSON-RPC methods asked, in order.
    fn methods(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .map(|(_, _, method, _)| method.clone())
            .collect()
    }
}

#[async_trait::async_trait]
impl SprTransport for Transport {
    async fn send(&self, request: TransportRequest) -> Result<TransportResponse, TransportError> {
        let call: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let method = call["method"].as_str().unwrap_or_default().to_string();
        self.seen.lock().unwrap().push((
            request.method.clone(),
            request.url.clone(),
            method.clone(),
            std::thread::current().id(),
        ));
        drop(
            self.held
                .1
                .wait_while(self.held.0.lock().unwrap(), |held| *held)
                .unwrap(),
        );
        let Some(result) = &self.result else {
            return Err(TransportError::Failed {
                reason: "connection refused".to_string(),
                status: None,
            });
        };
        let result = match method.as_str() {
            "getLatestBlockhash" => blockhash(),
            _ => result.clone(),
        };
        let body = serde_json::json!({ "jsonrpc": "2.0", "id": call["id"], "result": result });
        Ok(TransportResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "application/json".to_string())]),
            body: serde_json::to_vec(&body).unwrap(),
        })
    }
}

/// No account at the address asked for.
fn no_account() -> serde_json::Value {
    serde_json::json!({ "context": { "slot": 1 }, "value": null })
}

const LAST_VALID_BLOCK_HEIGHT: u64 = 9;

fn blockhash() -> serde_json::Value {
    serde_json::json!({
        "context": { "slot": 1 },
        "value": {
            "blockhash": "11111111111111111111111111111111",
            "lastValidBlockHeight": LAST_VALID_BLOCK_HEIGHT,
        },
    })
}

fn open(signer: &Keypair, transport: Arc<Transport>) -> Result<Arc<SprWallet>, WalletError> {
    let pubkey = signer.pubkey().to_string();
    let message = derivation_message(pubkey.clone())?;
    let signature = signer.sign_message(&message);
    block_on(SprWallet::open(
        config(),
        pubkey,
        signature.as_ref().to_vec(),
        transport,
    ))
}

#[test]
fn a_call_reaches_the_chain_through_the_applications_transport() {
    let transport = Transport::answering(no_account());
    let wallet = open(&Keypair::new(), Arc::clone(&transport)).unwrap();

    let status = block_on(wallet.registration_status()).unwrap();

    assert_eq!(status, RegistrationStatus::NotRegistered);
    assert_eq!(transport.methods(), ["getAccountInfo"]);
    let seen = transport.seen.lock().unwrap();
    let (http_method, url, _, thread) = &seen[0];
    assert_eq!((http_method.as_str(), url.as_str()), ("POST", RPC_URL));
    // The wallet waited for the answer on a thread of its own, not on the
    // caller's: a UI thread that calls the wallet is never held.
    assert_ne!(*thread, std::thread::current().id());
}

#[test]
fn a_transport_without_a_response_fails_the_call_with_its_reason() {
    let wallet = open(&Keypair::new(), Transport::failing()).unwrap();

    let failure = block_on(wallet.registration_status()).unwrap_err();

    let WalletError::Client { message } = &failure else {
        panic!("expected a client failure, got {failure:?}");
    };
    assert!(message.contains("connection refused"), "{message}");
}

#[test]
fn a_signature_of_another_message_does_not_open_the_wallet() {
    let signer = Keypair::new();
    let signature = signer.sign_message(b"not the derivation message");

    let failure = block_on(SprWallet::open(
        config(),
        signer.pubkey().to_string(),
        signature.as_ref().to_vec(),
        Transport::failing(),
    ))
    .err();

    assert_eq!(failure, Some(WalletError::InvalidDerivationSignature));
}

#[test]
fn the_exported_keys_open_the_same_wallet_without_a_signature() {
    let signer = Keypair::new();
    let wallet = open(&signer, Transport::failing()).unwrap();
    let address = block_on(wallet.shielded_address()).unwrap();
    let keys = block_on(wallet.export_keys()).unwrap();

    let reopened = block_on(SprWallet::open_with_keys(
        config(),
        signer.pubkey().to_string(),
        keys,
        Transport::failing(),
    ))
    .unwrap();

    assert_eq!(block_on(reopened.shielded_address()).unwrap(), address);
}

#[test]
fn a_closed_wallet_refuses_every_call() {
    let transport = Transport::answering(no_account());
    let wallet = open(&Keypair::new(), Arc::clone(&transport)).unwrap();

    block_on(wallet.discard());

    assert_eq!(
        block_on(wallet.registration_status()),
        Err(WalletError::WalletClosed)
    );
    assert_eq!(block_on(wallet.balances()), Err(WalletError::WalletClosed));
    assert!(transport.methods().is_empty());
}

#[test]
fn calls_made_at_once_all_resolve() {
    let transport = Transport::answering(no_account());
    let wallet = open(&Keypair::new(), Arc::clone(&transport)).unwrap();

    let statuses = block_on(futures_util::future::join_all(
        (0..8).map(|_| wallet.registration_status()),
    ));

    assert!(statuses
        .iter()
        .all(|status| *status == Ok(RegistrationStatus::NotRegistered)));
    assert_eq!(transport.methods().len(), 8);
}

#[test]
fn the_free_functions_report_the_wallet_crates_failures_as_data() {
    assert_eq!(sdk_version(), spr_mobile::sdk_version());
    assert!(default_proving_keys_url().starts_with("https://"));
    assert_eq!(
        derivation_message("not a key".to_string()),
        Err(WalletError::InvalidPubkey {
            value: "not a key".to_string()
        })
    );
    assert_eq!(
        poseidon_hash(vec![vec![0; 31]]),
        Err(WalletError::PoseidonInputLengthInvalid {
            index: 0,
            length: 31
        })
    );
    assert_eq!(poseidon_hash(vec![vec![0; 32]]).unwrap().len(), 32);
    let target = CacheTarget {
        sponsor: "not a key".to_string(),
        nonce: 1,
        tree_id: 0,
        expires_at: 0,
        slot: 0,
        max_priority_fee_lamports: 0,
        compute_unit_limit: 0,
    };
    assert!(cache_address(target).is_err());
}

#[test]
fn a_prepared_transaction_is_described_and_travels_back_into_the_wallet() {
    let signer = Keypair::new();
    let account = signer.pubkey().to_string();
    let wallet = open(&signer, Transport::answering(no_account())).unwrap();

    let pending = block_on(wallet.prepare_registration(None, Some(true)))
        .unwrap()
        .expect("an account without a record registers");

    assert_eq!(pending.operation(), Operation::Registration);
    assert_eq!(pending.fee_payer(), account);
    assert_eq!(pending.signers(), [account]);
    assert_eq!(pending.last_valid_block_height(), LAST_VALID_BLOCK_HEIGHT);
    assert_eq!(pending.priority_fee_lamports(), 0);
    assert!(pending.outputs().is_empty() && pending.cached_output().is_none());
    let message = pending.message();
    assert!(!message.is_empty());

    // The wallet checks the signatures of the object it was handed back,
    // before anything is sent.
    assert_eq!(
        block_on(wallet.submit(Arc::clone(&pending), vec![])),
        Err(WalletError::SignatureCountMismatch {
            expected: 1,
            got: 0
        })
    );
    assert_eq!(
        block_on(wallet.submit(Arc::clone(&pending), vec![vec![0; 64]])),
        Err(WalletError::SignatureInvalid)
    );
    assert_eq!(
        block_on(wallet.confirm(Arc::clone(&pending), "not a signature".to_string())),
        Err(WalletError::SignatureInvalid)
    );

    // The same transaction through a snapshot, and with a new blockhash.
    let snapshot = block_on(wallet.export_prepared_transaction(Arc::clone(&pending))).unwrap();
    let restored = block_on(wallet.restore_prepared_transaction(snapshot)).unwrap();
    assert_eq!(restored.message(), message);
    assert_eq!(restored.operation(), Operation::Registration);
    let refreshed = block_on(wallet.refresh(Arc::clone(&pending))).unwrap();
    assert_eq!(refreshed.signers(), pending.signers());
    assert_eq!(block_on(wallet.release(pending)), Ok(()));

    // A snapshot the wallet did not make is refused.
    assert!(block_on(wallet.restore_prepared_transaction("{}".to_string())).is_err());
}

#[test]
fn a_spend_is_refused_before_the_network_when_it_names_nothing_to_send() {
    let transport = Transport::answering(no_account());
    let wallet = open(&Keypair::new(), Arc::clone(&transport)).unwrap();
    let recipient = Keypair::new().pubkey().to_string();

    assert_eq!(
        block_on(wallet.prepare_spend(vec![], None, None, None, None)).err(),
        Some(WalletError::NoOutputs)
    );
    assert_eq!(
        block_on(wallet.prepare_spend(
            vec![Output::Private {
                recipient,
                amount: 0
            }],
            None,
            None,
            None,
            None
        ))
        .err(),
        Some(WalletError::AmountZero)
    );
    assert!(transport.methods().is_empty());
}

#[test]
fn the_proving_keys_answer_beside_the_wallet_and_outlive_it() {
    let wallet = open(&Keypair::new(), Transport::failing()).unwrap();
    let keys = block_on(wallet.proving_keys()).unwrap();
    block_on(wallet.discard());

    let pinned = block_on(keys.status()).unwrap();
    assert!(!pinned.is_empty());
    let needed = block_on(keys.needed(1, vec![2], 2)).unwrap();
    assert!(!needed.is_empty());
    assert!(needed
        .iter()
        .all(|name| pinned.iter().any(|key| key.name == *name)));
    assert_eq!(
        block_on(keys.needed(1, vec![99], 2)).err(),
        Some(WalletError::ProvingKeyUnknown {
            name: "transfer_confidential_1_99.key".to_string()
        })
    );
}

#[test]
fn a_key_file_that_is_not_there_does_not_load() {
    let missing = std::env::temp_dir().join("spr-uniffi-no-such.key");
    assert!(block_on(LocalProver::load(missing.display().to_string())).is_err());
}

#[test]
fn a_call_the_application_gave_up_on_still_ends_and_frees_the_wallet() {
    let transport = Transport::holding(no_account());
    let wallet = open(&Keypair::new(), Arc::clone(&transport)).unwrap();

    block_on(async {
        // A read that has the wallet to itself, stopped at its first request.
        let mut abandoned = Box::pin(wallet.balances());
        assert!(futures_util::poll!(&mut abandoned).is_pending());
        transport.wait_for_requests(1);
        // The application gives up: nothing waits for the answer any more.
        drop(abandoned);

        // The read is still running and still has the wallet: a call made
        // now waits for it.
        let mut next = Box::pin(wallet.registration_status());
        assert!(futures_util::poll!(&mut next).is_pending());
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(futures_util::poll!(&mut next).is_pending());

        transport.release();
        assert_eq!(next.await, Ok(RegistrationStatus::NotRegistered));
    });
}

#[test]
fn discard_refuses_new_calls_at_once_and_lets_the_running_one_answer() {
    let transport = Transport::holding(no_account());
    let wallet = open(&Keypair::new(), Arc::clone(&transport)).unwrap();

    block_on(async {
        let mut running = Box::pin(wallet.registration_status());
        assert!(futures_util::poll!(&mut running).is_pending());
        transport.wait_for_requests(1);

        // Discarded while that call is still out: it cannot finish yet.
        let mut discarding = Box::pin(wallet.discard());
        assert!(futures_util::poll!(&mut discarding).is_pending());

        // Nothing begins from here on, though the wallet is still there.
        assert_eq!(
            wallet.merging_enabled().await,
            Err(WalletError::WalletClosed)
        );
        assert_eq!(wallet.balances().await, Err(WalletError::WalletClosed));
        assert_eq!(
            wallet.shielded_address().await,
            Err(WalletError::WalletClosed)
        );
        assert_eq!(transport.methods().len(), 1);

        // The call that was running answers, and only then is it gone.
        transport.release();
        assert_eq!(running.await, Ok(RegistrationStatus::NotRegistered));
        discarding.await;
        assert_eq!(transport.methods().len(), 1);
    });
}
