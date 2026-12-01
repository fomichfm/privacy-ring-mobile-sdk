// The generated Swift bindings, compiled and run against the library on this
// Mac (scripts/test-swift.sh): a transport written in Swift answers the
// wallet, calls are awaited, and failures are caught as `WalletError`.
// No network: the transport answers every Solana RPC call itself.

import CryptoKit
import Foundation

/// What an application implements over `URLSession`. This one answers every
/// JSON-RPC call with "no account at that address" (a blockhash to
/// `getLatestBlockhash`), or fails every request.
final class CannedTransport: SprTransport, @unchecked Sendable {
    private let fails: Bool
    private let lock = NSLock()
    private var asked: [String] = []

    init(fails: Bool = false) { self.fails = fails }

    var methods: [String] { lock.withLock { asked } }

    func send(request: TransportRequest) async throws -> TransportResponse {
        let call = (try? JSONSerialization.jsonObject(with: request.body)) as? [String: Any] ?? [:]
        lock.withLock { asked.append(call["method"] as? String ?? "") }
        if fails { throw TransportError.Failed(reason: "connection refused", status: nil) }
        let value: Any = call["method"] as? String == "getLatestBlockhash"
            ? ["blockhash": "11111111111111111111111111111111", "lastValidBlockHeight": 9]
            : NSNull()
        let answer: [String: Any] = [
            "jsonrpc": "2.0",
            "id": call["id"] ?? 0,
            "result": ["context": ["slot": 1], "value": value],
        ]
        return TransportResponse(
            status: 200,
            headers: ["content-type": "application/json"],
            body: try JSONSerialization.data(withJSONObject: answer)
        )
    }
}

func base58(_ bytes: Data) -> String {
    let alphabet = Array("123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz")
    var digits: [UInt8] = []
    for byte in bytes {
        var carry = Int(byte)
        for index in digits.indices {
            carry += Int(digits[index]) << 8
            digits[index] = UInt8(carry % 58)
            carry /= 58
        }
        while carry > 0 {
            digits.append(UInt8(carry % 58))
            carry /= 58
        }
    }
    let zeros = bytes.prefix { $0 == 0 }.count
    return String(repeating: "1", count: zeros) + String(digits.reversed().map { alphabet[Int($0)] })
}

func check(_ condition: @autoclosure () -> Bool, _ what: String) {
    guard condition() else {
        FileHandle.standardError.write(Data("FAILED: \(what)\n".utf8))
        exit(1)
    }
    print("ok: \(what)")
}

let keys = FileManager.default.temporaryDirectory.path
// Every optional setting has a default.
let config = WalletConfig(
    rpcUrl: "https://rpc.example",
    indexerUrl: "https://indexer.example/v1/spr",
    provingKeyDir: keys
)

let signer = Curve25519.Signing.PrivateKey()
let account = base58(signer.publicKey.rawRepresentation)
let message = try derivationMessage(solanaPubkey: account)
let signature = try signer.signature(for: message)

check(
    sdkVersion().isEmpty == false && defaultProvingKeysUrl().hasPrefix("https://"),
    "the library answers plain calls"
)

let transport = CannedTransport()
let wallet = try await SprWallet.open(
    config: config,
    solanaPubkey: account,
    derivationSignature: signature,
    transport: transport
)
let status = try await wallet.registrationStatus()
check(status == .notRegistered, "a call reaches the chain through a Swift transport")
check(transport.methods == ["getAccountInfo"], "the transport saw the wallet's one request")

async let first = wallet.registrationStatus()
async let second = wallet.mergingEnabled()
let (firstStatus, merging) = try await (first, second)
check(firstStatus == .notRegistered && merging == false, "two calls made at once both resolve")

do {
    let refused = try await SprWallet.open(
        config: config,
        solanaPubkey: account,
        derivationSignature: try signer.signature(for: Data("another message".utf8)),
        transport: transport
    )
    _ = refused
    check(false, "a signature of another message is refused")
} catch WalletError.InvalidDerivationSignature {
    check(true, "a signature of another message is refused, as WalletError")
}

let offline = try await SprWallet.open(
    config: config,
    solanaPubkey: account,
    derivationSignature: signature,
    transport: CannedTransport(fails: true)
)
do {
    _ = try await offline.registrationStatus()
    check(false, "a transport that throws fails the call")
} catch WalletError.Client(let reason) {
    check(reason.contains("connection refused"), "a transport that throws fails the call with its reason")
}

// An object the wallet returned goes back into it.
guard let registration = try await wallet.prepareRegistration(enableMerging: true) else {
    check(false, "an account without a record registers")
    exit(1)
}
check(
    registration.operation() == .registration && registration.signers() == [account]
        && registration.feePayer() == account && registration.lastValidBlockHeight() == 9,
    "a prepared transaction says what it does, who signs and who pays"
)
do {
    _ = try await wallet.submit(pending: registration, signatures: [])
    check(false, "a transaction without its signature is not sent")
} catch WalletError.SignatureCountMismatch(let expected, let got) {
    check(expected == 1 && got == 0, "a transaction without its signature is refused, with the counts")
}
let snapshot = try await wallet.exportPreparedTransaction(pending: registration)
let restored = try await wallet.restorePreparedTransaction(snapshot: snapshot)
check(restored.message() == registration.message(), "a snapshot restores the same message")
try await wallet.release(pending: registration)

do {
    _ = try await wallet.prepareSpend(outputs: [])
    check(false, "a spend to nobody is refused")
} catch WalletError.NoOutputs {
    check(true, "a spend to nobody is refused before the network")
}

let provingKeys = try await wallet.provingKeys()
let pinned = try await provingKeys.status()
let needed = try await provingKeys.needed(maxInputs: 1, outputs: [2], maxMergeInputs: 2)
check(!pinned.isEmpty && !needed.isEmpty, "the proving keys list what is pinned and what a spend needs")

let saved = try await wallet.exportKeys()
let reopened = try await SprWallet.openWithKeys(
    config: config,
    solanaPubkey: account,
    keys: saved,
    transport: transport
)
let address = try await wallet.shieldedAddress()
let reopenedAddress = try await reopened.shieldedAddress()
check(address == reopenedAddress, "the exported keys open the same wallet")

await wallet.discard()
do {
    _ = try await wallet.balances()
    check(false, "a closed wallet refuses")
} catch WalletError.WalletClosed {
    check(true, "a closed wallet refuses, as WalletError")
}

print("swift bindings: all checks passed")
