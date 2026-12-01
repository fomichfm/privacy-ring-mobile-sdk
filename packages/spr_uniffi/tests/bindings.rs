//! The bindings' own behaviour, driven from Rust as Swift and Kotlin drive
//! them: a transport the application implements, calls that run on the
//! library's threads, failures as data. What the wallet itself does is the
//! wallet crate's to test.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    thread::ThreadId,
};

use futures_executor::block_on;
use solana_keypair::Keypair;
use solana_signer::Signer;
use spr_uniffi::{
    cache_address, derivation_message, poseidon_hash, sdk_version, CacheTarget, RegistrationStatus,
    SprTransport, SprWallet, TransportError, TransportRequest, TransportResponse, WalletConfig,
    WalletError,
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
/// Solana JSON-RPC call with `result`, or fails every request.
struct Transport {
    result: Option<serde_json::Value>,
    seen: Mutex<Vec<(String, String, String, ThreadId)>>,
}

impl Transport {
    fn answering(result: serde_json::Value) -> Arc<Self> {
        Arc::new(Self {
            result: Some(result),
            seen: Mutex::default(),
        })
    }

    fn failing() -> Arc<Self> {
        Arc::new(Self {
            result: None,
            seen: Mutex::default(),
        })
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
            method,
            std::thread::current().id(),
        ));
        let Some(result) = &self.result else {
            return Err(TransportError::Failed {
                reason: "connection refused".to_string(),
                status: None,
            });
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
    assert_eq!(sdk_version(), env!("CARGO_PKG_VERSION"));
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
