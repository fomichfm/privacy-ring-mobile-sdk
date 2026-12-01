// The generated Kotlin bindings, compiled and run on the JVM against the
// library on this machine (scripts/test-kotlin.sh): a transport written in
// Kotlin answers the wallet, calls are suspended, and failures are caught as
// `WalletException`. No network: the transport answers every Solana RPC call
// itself.

import dev.helius.spr.mobile.Operation
import dev.helius.spr.mobile.RegistrationStatus
import dev.helius.spr.mobile.SprTransport
import dev.helius.spr.mobile.SprWallet
import dev.helius.spr.mobile.TransportException
import dev.helius.spr.mobile.TransportRequest
import dev.helius.spr.mobile.TransportResponse
import dev.helius.spr.mobile.WalletConfig
import dev.helius.spr.mobile.WalletException
import dev.helius.spr.mobile.defaultProvingKeysUrl
import dev.helius.spr.mobile.derivationMessage
import dev.helius.spr.mobile.sdkVersion
import java.math.BigInteger
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.Signature
import java.util.Collections
import kotlin.system.exitProcess
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking

/**
 * What an application implements over OkHttp. This one answers every
 * JSON-RPC call with "no account at that address" (a blockhash to
 * `getLatestBlockhash`), or fails every request.
 */
class CannedTransport(private val fails: Boolean = false) : SprTransport {
    val methods: MutableList<String> = Collections.synchronizedList(mutableListOf())

    override suspend fun send(request: TransportRequest): TransportResponse {
        val call = String(request.body)
        val method = Regex("\"method\":\"([^\"]+)\"").find(call)?.groupValues?.get(1) ?: ""
        methods += method
        if (fails) throw TransportException.Failed("connection refused", null)
        val id = Regex("\"id\":(\\d+)").find(call)?.groupValues?.get(1) ?: "0"
        val value = if (method == "getLatestBlockhash") {
            """{"blockhash":"11111111111111111111111111111111","lastValidBlockHeight":9}"""
        } else {
            "null"
        }
        val answer = """{"jsonrpc":"2.0","id":$id,"result":{"context":{"slot":1},"value":$value}}"""
        return TransportResponse(
            status = 200u,
            headers = mapOf("content-type" to "application/json"),
            body = answer.toByteArray(),
        )
    }
}

fun base58(bytes: ByteArray): String {
    val alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    var value = BigInteger(1, bytes)
    val text = StringBuilder()
    val base = BigInteger.valueOf(58)
    while (value.signum() > 0) {
        val (quotient, remainder) = value.divideAndRemainder(base)
        text.append(alphabet[remainder.toInt()])
        value = quotient
    }
    repeat(bytes.takeWhile { it == 0.toByte() }.size) { text.append('1') }
    return text.reverse().toString()
}

fun sign(keys: KeyPair, message: ByteArray): ByteArray =
    Signature.getInstance("Ed25519").run {
        initSign(keys.private)
        update(message)
        sign()
    }

fun check(condition: Boolean, what: String) {
    if (!condition) {
        System.err.println("FAILED: $what")
        exitProcess(1)
    }
    println("ok: $what")
}

fun main() = runBlocking {
    // Every optional setting has a default.
    val config = WalletConfig(
        rpcUrl = "https://rpc.example",
        indexerUrl = "https://indexer.example/v1/spr",
        provingKeyDir = System.getProperty("java.io.tmpdir"),
    )

    val keys = KeyPairGenerator.getInstance("Ed25519").generateKeyPair()
    // The last 32 bytes of the encoded key are the raw Ed25519 public key.
    val account = base58(keys.public.encoded.takeLast(32).toByteArray())
    val signature = sign(keys, derivationMessage(account))

    check(
        sdkVersion().isNotEmpty() && defaultProvingKeysUrl().startsWith("https://"),
        "the library answers plain calls",
    )

    val transport = CannedTransport()
    val wallet = SprWallet.open(config, account, signature, transport)
    check(
        wallet.registrationStatus() == RegistrationStatus.NOT_REGISTERED,
        "a call reaches the chain through a Kotlin transport",
    )
    check(transport.methods == listOf("getAccountInfo"), "the transport saw the wallet's one request")

    val first = async { wallet.registrationStatus() }
    val second = async { wallet.mergingEnabled() }
    check(
        first.await() == RegistrationStatus.NOT_REGISTERED && !second.await(),
        "two calls made at once both resolve",
    )

    try {
        SprWallet.open(config, account, sign(keys, "another message".toByteArray()), transport)
        check(false, "a signature of another message is refused")
    } catch (failure: WalletException.InvalidDerivationSignature) {
        check(true, "a signature of another message is refused, as WalletException")
    }

    val offline = SprWallet.open(config, account, signature, CannedTransport(fails = true))
    try {
        offline.registrationStatus()
        check(false, "a transport that throws fails the call")
    } catch (failure: WalletException.Client) {
        check(
            "connection refused" in failure.reason,
            "a transport that throws fails the call with its reason",
        )
    }

    // An object the wallet returned goes back into it.
    val registration = wallet.prepareRegistration(enableMerging = true)
    check(registration != null, "an account without a record registers")
    registration!!
    check(
        registration.operation() == Operation.Registration && registration.signers() == listOf(account) &&
            registration.feePayer() == account && registration.lastValidBlockHeight() == 9uL,
        "a prepared transaction says what it does, who signs and who pays",
    )
    try {
        wallet.submit(registration, emptyList())
        check(false, "a transaction without its signature is not sent")
    } catch (failure: WalletException.SignatureCountMismatch) {
        check(
            failure.expected == 1uL && failure.got == 0uL,
            "a transaction without its signature is refused, with the counts",
        )
    }
    val snapshot = wallet.exportPreparedTransaction(registration)
    val restored = wallet.restorePreparedTransaction(snapshot)
    check(restored.message().contentEquals(registration.message()), "a snapshot restores the same message")
    wallet.release(registration)

    try {
        wallet.prepareSpend(emptyList())
        check(false, "a spend to nobody is refused")
    } catch (failure: WalletException.NoOutputs) {
        check(true, "a spend to nobody is refused before the network")
    }

    val provingKeys = wallet.provingKeys()
    check(
        provingKeys.status().isNotEmpty() && provingKeys.needed(1u, listOf(2u), 2u).isNotEmpty(),
        "the proving keys list what is pinned and what a spend needs",
    )

    val reopened = SprWallet.openWithKeys(config, account, wallet.exportKeys(), transport)
    check(
        wallet.shieldedAddress() == reopened.shieldedAddress(),
        "the exported keys open the same wallet",
    )

    wallet.discard()
    try {
        wallet.balances()
        check(false, "a closed wallet refuses")
    } catch (failure: WalletException.WalletClosed) {
        check(true, "a closed wallet refuses, as WalletException")
    }

    println("kotlin bindings: all checks passed")
}
