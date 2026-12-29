//! `.eth` names through `ETHRegistrarController` (v3).
//!
//! status-go's ENS service knows `.stateofus.eth` only — `ens_ownerOf`,
//! `ens_expireAt`, `ens_addressOf` — and has no methods for the registrar's
//! `available`, `rentPrice` or `makeCommitment`. Those are plain `eth_call`s, so
//! they go through the local RPC forwarder (`core::rpc_proxy`), the same path
//! status-go itself uses; no provider URL and no key is involved on the read
//! side.
//!
//! ABI encoding is written by hand because the registrar's registration tuple
//! contains a `string` and a `bytes[]`. Every builder is checked against
//! calldata produced by `cast` in the tests, so the vectors are not hand-made.
//!
//! The two transactions (commit, then register after the controller's minimum
//! age) live in the next layer: this module only builds their calldata and
//! reads the chain.

use crate::appdirs;
use crate::core::backend::Backend;
use crate::core::error::{AppError, AppResult};
use crate::router::{is_address, strip_hex_prefix};
use serde::{Deserialize, Serialize};
use sha3::{Digest, Keccak256};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// `ETHRegistrarController` v3 on mainnet.
pub const CONTROLLER: &str = "0x253553366Da8546fC250F225fe3d25d0C782303b";
/// `BaseRegistrar` on mainnet.
pub const REGISTRAR: &str = "0x57f1887a8BF19b14fC0dF6Fd9B2Acc9Af147eA85";
/// The ENS registry on mainnet.
pub const REGISTRY: &str = "0x00000000000C2E074eC69A0dFb2997BA6C7d2e1e";

/// Seconds in a year: the controller's `duration` is in seconds.
pub const SECONDS_PER_YEAR: u64 = 31_536_000;

/// Address with no code: the resolver a fresh registration starts without.
pub const ZERO_ADDRESS: &str = "0x0000000000000000000000000000000000000000";

/// Chain the addresses above belong to. `.eth` names are not transferable
/// between networks, so a second deployment means a second set of constants.
pub const CHAIN_MAINNET: u64 = 1;

/// How long to wait for a transaction receipt before reporting it as not mined.
const RECEIPT_TIMEOUT: Duration = Duration::from_secs(300);
/// Receipt poll interval: fast at first, slower after the first attempts.
const RECEIPT_POLL_FAST: Duration = Duration::from_secs(2);
const RECEIPT_POLL_SLOW: Duration = Duration::from_secs(6);

/// Where the local forwarder listens, once it has started.
static PROXY: OnceLock<(u16, String)> = OnceLock::new();

/// Remembers the forwarder address; called when the forwarder starts.
pub fn set_proxy(port: u16, secret: String) {
    let _ = PROXY.set((port, secret));
}

// ---------- The name ----------

/// A validated label: 3–63 lowercase latin letters, digits or hyphens, no
/// leading or trailing hyphen. Accepts `stauri` and `stauri.eth`.
///
/// # Errors
/// `Config` with the same wording the purchase script uses.
pub fn label_of(input: &str) -> AppResult<String> {
    let mut label = input.trim().to_ascii_lowercase();
    if let Some(rest) = label.strip_suffix(".eth") {
        label = rest.to_string();
    }
    let bytes = label.as_bytes();
    let ok = (3..=63).contains(&bytes.len())
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        && !label.starts_with('-')
        && !label.ends_with('-');
    if ok {
        Ok(label)
    } else {
        Err(AppError::config(
            "имя должно быть 3–63 символа: строчные латинские буквы, цифры, дефис",
        ))
    }
}

/// `namehash(label.eth)` as the registry stores it.
pub fn node_for(label: &str) -> [u8; 32] {
    crate::ens::namehash(&format!("{label}.eth"))
}

// ---------- ABI ----------

fn selector(signature: &str) -> [u8; 4] {
    let digest = Keccak256::digest(signature.as_bytes());
    [digest[0], digest[1], digest[2], digest[3]]
}

fn word(number: u128) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[16..].copy_from_slice(&number.to_be_bytes());
    out
}

fn address_word(address: &str) -> AppResult<[u8; 32]> {
    let hex = address.trim().trim_start_matches("0x");
    if hex.len() != 40 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::config(format!("address: {address}")));
    }
    let mut out = [0u8; 32];
    for i in 0..20 {
        out[12 + i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|e| AppError::config(format!("address: {e}")))?;
    }
    Ok(out)
}

fn bytes32_word(hex: &str) -> AppResult<[u8; 32]> {
    let hex = hex.trim().trim_start_matches("0x");
    if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::config("bytes32: expected 32 bytes"));
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|e| AppError::config(format!("bytes32: {e}")))?;
    }
    Ok(out)
}

fn padded(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    while !out.len().is_multiple_of(32) {
        out.push(0);
    }
    out
}

/// The tail of a dynamic `string`: length, then the padded bytes.
fn string_tail(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = word(bytes.len() as u128).to_vec();
    out.extend(padded(bytes));
    out
}

/// Everything `register` and `makeCommitment` take, minus the two output fields
/// this client always sends empty: a fresh name has no resolver and no referrer.
#[derive(Debug, Clone)]
pub struct Registration {
    pub label: String,
    pub owner: String,
    pub duration: u64,
    pub secret: [u8; 32],
    pub reverse: bool,
}

/// The registration tuple, without the leading offset.
///
/// Layout: eight head words (string offset, owner, duration, secret, resolver,
/// `bytes[]` offset, reverse flag, referrer), then the string, then the empty
/// `bytes[]`. The offsets are relative to the start of the tuple.
fn registration_tuple(registration: &Registration) -> AppResult<Vec<u8>> {
    let string = string_tail(&registration.label);
    let mut head = Vec::with_capacity(8 * 32);
    head.extend(word(8 * 32)); // string offset: the head is eight words
    head.extend(address_word(&registration.owner)?);
    head.extend(word(registration.duration as u128));
    head.extend(registration.secret);
    head.extend(address_word(ZERO_ADDRESS)?);
    head.extend(word(8 * 32 + string.len() as u128)); // bytes[] offset
    head.extend(word(u128::from(registration.reverse)));
    head.extend([0u8; 32]); // referrer: bytes32 zero
    let mut out = head;
    out.extend(string);
    out.extend(word(0)); // bytes[]: empty
    Ok(out)
}

/// A call with one dynamic tuple argument.
fn with_tuple(signature: &str, tuple: Vec<u8>) -> Vec<u8> {
    let mut out = selector(signature).to_vec();
    out.extend(word(32)); // offset of the tuple
    out.extend(tuple);
    out
}

/// `available(string)(bool)`.
pub fn calldata_available(label: &str) -> Vec<u8> {
    let mut out = selector("available(string)").to_vec();
    out.extend(word(32));
    out.extend(string_tail(label));
    out
}

/// `rentPrice(string,uint256)(uint256,uint256)`.
pub fn calldata_rent_price(label: &str, duration: u64) -> Vec<u8> {
    let mut out = selector("rentPrice(string,uint256)").to_vec();
    out.extend(word(64)); // string comes after the two head words
    out.extend(word(duration as u128));
    out.extend(string_tail(label));
    out
}

/// `makeCommitment((string,address,uint256,bytes32,address,bytes[],uint8,bytes32))(bytes32)`.
///
/// # Errors
/// `Config` when the owner address is not valid hex.
pub fn calldata_make_commitment(registration: &Registration) -> AppResult<Vec<u8>> {
    let tuple = registration_tuple(registration)?;
    Ok(with_tuple(
        "makeCommitment((string,address,uint256,bytes32,address,bytes[],uint8,bytes32))",
        tuple,
    ))
}

/// `register((string,address,uint256,bytes32,address,bytes[],uint8,bytes32))`.
///
/// # Errors
/// `Config` when the owner address is not valid hex.
pub fn calldata_register(registration: &Registration) -> AppResult<Vec<u8>> {
    let tuple = registration_tuple(registration)?;
    Ok(with_tuple(
        "register((string,address,uint256,bytes32,address,bytes[],uint8,bytes32))",
        tuple,
    ))
}

/// `commit(bytes32)`.
pub fn calldata_commit(commitment: &[u8; 32]) -> Vec<u8> {
    let mut out = selector("commit(bytes32)").to_vec();
    out.extend(commitment);
    out
}

/// `controllers(address)(bool)` on `BaseRegistrar`.
///
/// # Errors
/// `Config` when the address is not valid hex.
pub fn calldata_controllers(controller: &str) -> AppResult<Vec<u8>> {
    let mut out = selector("controllers(address)").to_vec();
    out.extend(address_word(controller)?);
    Ok(out)
}

/// `minCommitmentAge()` on the controller.
pub fn calldata_min_commitment_age() -> Vec<u8> {
    selector("minCommitmentAge()").to_vec()
}

/// `owner(bytes32)` on the registry.
pub fn calldata_owner(node: &[u8; 32]) -> Vec<u8> {
    let mut out = selector("owner(bytes32)").to_vec();
    out.extend(node);
    out
}

/// `commitments(bytes32)(uint256)` on the controller: the time a commitment
/// was made, or zero.
pub fn calldata_commitments(commitment: &[u8; 32]) -> Vec<u8> {
    let mut out = selector("commitments(bytes32)").to_vec();
    out.extend(commitment);
    out
}

/// `resolver(bytes32)` on the registry.
pub fn calldata_resolver(node: &[u8; 32]) -> Vec<u8> {
    let mut out = selector("resolver(bytes32)").to_vec();
    out.extend(node);
    out
}

// ---------- Decoding ----------

fn first_word(data: &[u8]) -> AppResult<&[u8]> {
    if data.len() < 32 {
        return Err(AppError::network(format!(
            "eth_call: expected 32 bytes, got {}",
            data.len()
        )));
    }
    Ok(&data[..32])
}

/// The word as a number. Rejects values that do not fit `u128`.
///
/// # Errors
/// `Network` when the answer is shorter than a word or larger than `u128`.
pub fn decode_u128(data: &[u8]) -> AppResult<u128> {
    let word = first_word(data)?;
    if word[..16].iter().any(|b| *b != 0) {
        return Err(AppError::network("eth_call: value exceeds u128"));
    }
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&word[16..]);
    Ok(u128::from_be_bytes(bytes))
}

/// Two numbers, as `rentPrice` returns `(base, premium)`.
///
/// # Errors
/// `Network` when the answer is shorter than two words.
pub fn decode_pair(data: &[u8]) -> AppResult<(u128, u128)> {
    if data.len() < 64 {
        return Err(AppError::network(format!(
            "eth_call: expected 64 bytes, got {}",
            data.len()
        )));
    }
    Ok((decode_u128(&data[..32])?, decode_u128(&data[32..64])?))
}

/// A bool, encoded as the low byte of a word.
///
/// # Errors
/// `Network` when the answer is shorter than a word.
pub fn decode_bool(data: &[u8]) -> AppResult<bool> {
    Ok(decode_u128(data)? != 0)
}

/// An address: the last twenty bytes of the word, lowercase hex with `0x`.
///
/// # Errors
/// `Network` when the answer is shorter than a word.
pub fn decode_address(data: &[u8]) -> AppResult<String> {
    let word = first_word(data)?;
    Ok(format!(
        "0x{}",
        word[12..]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    ))
}

// ---------- Chain reads ----------

fn hex0x(bytes: &[u8]) -> String {
    format!(
        "0x{}",
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
    )
}

fn unhex(value: &str) -> AppResult<Vec<u8>> {
    let hex = value.trim().trim_start_matches("0x");
    if !hex.len().is_multiple_of(2) {
        return Err(AppError::network("eth_call: odd-length answer"));
    }
    (0..hex.len() / 2)
        .map(|i| {
            u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
                .map_err(|e| AppError::network(format!("eth_call: {e}")))
        })
        .collect()
}

/// One JSON-RPC method through the local forwarder, blocking.
///
/// Used by the dApp provider for the read-only methods it forwards. The caller
/// decides which methods are allowed; this helper passes whatever it is given.
///
/// # Errors
/// `Config` when the forwarder has not started, `Network` for a transport
/// failure, an RPC error or a reply without a result.
pub fn rpc_call_sync(
    chain_id: u64,
    method: &str,
    params: serde_json::Value,
) -> AppResult<serde_json::Value> {
    let (port, secret) = PROXY
        .get()
        .ok_or_else(|| AppError::config("RPC-форвардер ещё не запущен"))?;
    let url = format!("http://127.0.0.1:{port}/{secret}/{chain_id}");
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params,
    });
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| AppError::network(format!("RPC-клиент: {e}")))?;
    let answer: serde_json::Value = client
        .post(&url)
        .json(&body)
        .send()
        .map_err(|e| AppError::network(format!("{method}: {e}")))?
        .json()
        .map_err(|e| AppError::network(format!("{method}: ответ не JSON: {e}")))?;
    if let Some(error) = answer.get("error") {
        return Err(AppError::network(format!("{method}: {error}")));
    }
    answer
        .get("result")
        .cloned()
        .ok_or_else(|| AppError::network(format!("{method}: пустой результат")))
}

/// What a transaction receipt says about the transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxOutcome {
    /// Mined and executed successfully.
    Confirmed { block: u64 },
    /// Mined, but the contract rejected the call.
    Reverted { block: u64 },
}

/// Parses an `eth_getTransactionReceipt` result: `None` while the transaction
/// is still pending.
fn parse_receipt(value: &serde_json::Value) -> AppResult<Option<TxOutcome>> {
    if value.is_null() {
        return Ok(None);
    }
    let block = value
        .get("blockNumber")
        .and_then(|b| b.as_str())
        .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0);
    match value.get("status").and_then(|s| s.as_str()) {
        Some("0x1") => Ok(Some(TxOutcome::Confirmed { block })),
        Some("0x0") => Ok(Some(TxOutcome::Reverted { block })),
        Some(other) => Err(AppError::network(format!(
            "receipt without a known status: {other}"
        ))),
        None => Err(AppError::network("receipt without a status")),
    }
}

/// Reads one receipt through the application's RPC forwarder.
///
/// The forwarder is the chain path this module already uses for `eth_call`:
/// `eth_getTransactionReceipt` is not reachable through status-go's `CallRPC`
/// (see `swap.rs`), while the forwarder proxies it to the configured provider.
async fn receipt_once(chain_id: u64, tx_hash: &str) -> AppResult<Option<TxOutcome>> {
    let hash = tx_hash.to_string();
    let value = tokio::task::spawn_blocking(move || {
        rpc_call_sync(
            chain_id,
            "eth_getTransactionReceipt",
            serde_json::json!([hash]),
        )
    })
    .await
    .map_err(|e| AppError::internal(format!("receipt: {e}")))??;
    parse_receipt(&value)
}

/// Waits until the transaction is mined and returns whether the contract
/// accepted it.
///
/// A node that has not seen the transaction yet answers `null`; transient RPC
/// errors are retried until the deadline. The transaction may never be mined
/// (dropped from the mempool), so the wait is bounded and a timeout is an
/// error, never a success.
///
/// # Errors
/// `Backend` when the transaction is still not mined after `RECEIPT_TIMEOUT`;
/// `Internal` when the blocking RPC task panics.
pub async fn wait_for_receipt(chain_id: u64, tx_hash: &str) -> AppResult<TxOutcome> {
    let deadline = tokio::time::Instant::now() + RECEIPT_TIMEOUT;
    let mut attempt = 0u32;
    let mut last_error: Option<String> = None;
    loop {
        match receipt_once(chain_id, tx_hash).await {
            Ok(Some(outcome)) => return Ok(outcome),
            // Still pending: the transaction is known, no error to report yet.
            Ok(None) => {}
            // No RPC forwarder means no receipt will ever come: fail at once
            // instead of polling until the deadline.
            Err(e) if e.kind == crate::core::error::ErrorKind::Config => return Err(e),
            Err(e) => last_error = Some(e.message),
        }
        if tokio::time::Instant::now() >= deadline {
            let detail = last_error
                .map(|e| format!(" (last error: {e})"))
                .unwrap_or_default();
            return Err(AppError::backend(format!(
                "transaction {tx_hash}: no receipt after {} s{detail}",
                RECEIPT_TIMEOUT.as_secs()
            )));
        }
        let delay = if attempt < 10 {
            RECEIPT_POLL_FAST
        } else {
            RECEIPT_POLL_SLOW
        };
        tokio::time::sleep(delay).await;
        attempt += 1;
    }
}

/// One `eth_call` through the local forwarder, blocking.
///
/// Host functions of the sandbox are synchronous — they run inside a plugin
/// call — so the blocking client is the one they use; the async wrapper is for
/// commands and the purchase task.
///
/// # Errors
/// `Config` when the forwarder has not started, `Network` for a transport
/// failure, an RPC error or an undecodable answer.
pub fn eth_call_sync(chain_id: u64, to: &str, data: &[u8]) -> AppResult<Vec<u8>> {
    let (port, secret) = PROXY
        .get()
        .ok_or_else(|| AppError::config("RPC-форвардер ещё не запущен"))?;
    let url = format!("http://127.0.0.1:{port}/{secret}/{chain_id}");
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "eth_call",
        "params": [{"to": to, "data": hex0x(data)}, "latest"],
    });
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| AppError::network(format!("RPC-клиент: {e}")))?;
    let answer: serde_json::Value = client
        .post(&url)
        .json(&body)
        .send()
        .map_err(|e| AppError::network(format!("eth_call: {e}")))?
        .json()
        .map_err(|e| AppError::network(format!("eth_call: ответ не JSON: {e}")))?;
    if let Some(error) = answer.get("error") {
        return Err(AppError::network(format!("eth_call: {error}")));
    }
    let result = answer
        .get("result")
        .and_then(|r| r.as_str())
        .ok_or_else(|| AppError::network("eth_call: пустой результат"))?;
    unhex(result)
}

/// The async form: the blocking call runs on the pool, never on the runtime thread.
///
/// # Errors
/// As [`eth_call_sync`], plus `Internal` when the blocking task panics.
pub async fn eth_call(chain_id: u64, to: &str, data: &[u8]) -> AppResult<Vec<u8>> {
    let to = to.to_string();
    let data = data.to_vec();
    tokio::task::spawn_blocking(move || eth_call_sync(chain_id, &to, &data))
        .await
        .map_err(|e| AppError::internal(format!("eth_call: {e}")))?
}

/// What one quote says about a name.
#[derive(Debug, Clone, Serialize)]
pub struct EthQuote {
    pub available: bool,
    /// Rent for the whole term, wei.
    pub rent: String,
    /// Part of `rent` that is the premium, wei.
    pub premium: String,
    /// Whether `BaseRegistrar` authorizes the controller. When false,
    /// `register()` reverts inside the contract — for every client, not just
    /// this one.
    pub controller_ok: bool,
    /// Seconds the commitment must age before `register`.
    pub min_age: u64,
    pub owner: String,
    pub resolver: String,
}

/// Reads availability, price, controller authorization and the registry state.
///
/// # Errors
/// `Config` on an unsupported chain or a bad name; `Network` when a read fails.
/// Nothing here needs a password or a key.
pub fn quote_sync(chain_id: u64, input: &str, years: u32) -> AppResult<EthQuote> {
    if chain_id != CHAIN_MAINNET {
        return Err(AppError::config(
            "имена .eth поддерживаются только в mainnet",
        ));
    }
    if years == 0 || years > 10 {
        return Err(AppError::config("срок аренды: от 1 до 10 лет"));
    }
    let label = label_of(input)?;
    let duration = years as u64 * SECONDS_PER_YEAR;
    let node = node_for(&label);

    let available = decode_bool(&eth_call_sync(
        chain_id,
        CONTROLLER,
        &calldata_available(&label),
    )?)?;
    let (base, premium) = decode_pair(&eth_call_sync(
        chain_id,
        CONTROLLER,
        &calldata_rent_price(&label, duration),
    )?)?;
    let controller_ok = decode_bool(&eth_call_sync(
        chain_id,
        REGISTRAR,
        &calldata_controllers(CONTROLLER)?,
    )?)?;
    let min_age = decode_u128(&eth_call_sync(
        chain_id,
        CONTROLLER,
        &calldata_min_commitment_age(),
    )?)? as u64;
    let owner = decode_address(&eth_call_sync(chain_id, REGISTRY, &calldata_owner(&node))?)?;
    let resolver = decode_address(&eth_call_sync(
        chain_id,
        REGISTRY,
        &calldata_resolver(&node),
    )?)?;

    Ok(EthQuote {
        available,
        rent: (base + premium).to_string(),
        premium: premium.to_string(),
        controller_ok,
        min_age,
        owner,
        resolver,
    })
}

/// The Status username registrar on mainnet, from `internal/contracts/registrar`
/// in status-go. Hardcoded there and here: the contract owns `stateofus.eth`,
/// so the ENS registry's `owner()` names the registrar, never the person.
pub const STATEFUS_REGISTRAR: &str = "0xDB5ac1a559b02E12F29fC0eC0e37Be8E046DEF49";

/// `getAccountOwner(bytes32)(address)` on the Status registrar.
pub fn calldata_account_owner(label_hash: &[u8; 32]) -> Vec<u8> {
    let mut out = selector("getAccountOwner(bytes32)").to_vec();
    out.extend(label_hash);
    out
}

/// Owner of `<label>.stateofus.eth` as the Status registrar records it.
///
/// The same read status-go performs for `ens_ownerOf`: `UsernameToLabel` is
/// `keccak256` of the bare label, and the answer comes from the registrar, not
/// from the ENS registry, where these names have no owner of their own. Written
/// as a plain `eth_call` because the plugin's quote is synchronous — the RPC
/// forwarder reaches the chain, while status-go's service methods are not on
/// that path.
///
/// # Errors
/// `Network` when the call fails. A free name answers with the zero address,
/// returned as is, not as an error.
pub fn stateofus_owner_sync(label: &str) -> AppResult<String> {
    let digest: [u8; 32] = Keccak256::digest(label.trim().to_lowercase().as_bytes()).into();
    decode_address(&eth_call_sync(
        CHAIN_MAINNET,
        STATEFUS_REGISTRAR,
        &calldata_account_owner(&digest),
    )?)
}

/// The async form of [`quote_sync`], for commands.
///
/// # Errors
/// As [`quote_sync`].
pub async fn quote(chain_id: u64, input: &str, years: u32) -> AppResult<EthQuote> {
    let input = input.to_string();
    tokio::task::spawn_blocking(move || quote_sync(chain_id, &input, years))
        .await
        .map_err(|e| AppError::internal(format!("quote: {e}")))?
}

// ---------- Commit state ----------

/// The secret and commitment, kept between the two transactions.
///
/// The controller makes the buyer wait `minCommitmentAge` (a minute on
/// mainnet), and the secret must be the same in `register` as in `commit`;
/// losing it after the first transaction costs a second commit and a second
/// wait. Until the purchase finishes this file is as sensitive as a pending
/// signature, so it is written 0600 — the same rule the purchase script uses.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CommitState {
    name: String,
    owner: String,
    secret: String,
    commitment: String,
    duration: u64,
    chain_id: u64,
    updated: u64,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn state_dir() -> AppResult<PathBuf> {
    let base =
        appdirs::data_dir().ok_or_else(|| AppError::config("no application data directory"))?;
    let dir = base.join("ens");
    std::fs::create_dir_all(&dir).map_err(|e| AppError::io(format!("{}: {e}", dir.display())))?;
    Ok(dir)
}

fn load_state_at(dir: &Path, chain_id: u64, label: &str) -> Option<CommitState> {
    let bytes = std::fs::read(dir.join(format!("{chain_id}-{label}.json"))).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn save_state_at(dir: &Path, state: &CommitState) -> AppResult<()> {
    let path = dir.join(format!("{}-{}.json", state.chain_id, state.name));
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|e| AppError::internal(format!("ens state: {e}")))?;
    std::fs::write(&path, bytes).map_err(|e| AppError::io(format!("{}: {e}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn load_state(chain_id: u64, label: &str) -> Option<CommitState> {
    load_state_at(&state_dir().ok()?, chain_id, label)
}

fn save_state(state: &CommitState) -> AppResult<()> {
    save_state_at(&state_dir()?, state)
}

fn clear_state(chain_id: u64, label: &str) {
    if let Ok(dir) = state_dir() {
        let _ = std::fs::remove_file(dir.join(format!("{chain_id}-{label}.json")));
    }
}

/// 32 random bytes for the commitment. Not a key, but while the commitment is
/// live it registers the name for the chosen owner.
fn fresh_secret() -> [u8; 32] {
    let mut secret = [0u8; 32];
    if getrandom::getrandom(&mut secret).is_err() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        for (i, byte) in secret.iter_mut().enumerate() {
            *byte = ((now >> (i * 8)) & 0xff) as u8;
        }
    }
    secret
}

/// A purchase ready for the two transactions.
#[derive(Debug, Clone)]
pub struct Purchase {
    pub registration: Registration,
    pub commitment: [u8; 32],
    /// A commitment with this secret is already on chain.
    pub committed: bool,
}

// ---------- The two transactions ----------

/// Sends one contract call: build, sign, send.
///
/// The password never leaves this function, and the calldata is built here
/// rather than by a caller, so nothing can redirect the call between building
/// and signing.
async fn send_contract_call(
    chain_id: u64,
    from: &str,
    to: &str,
    value_wei: u128,
    data: &[u8],
    password: &str,
) -> AppResult<String> {
    if password.is_empty() {
        return Err(AppError::config("password is required"));
    }
    let backend = Backend::new();
    crate::ens::ensure_account_member(backend, from).await?;

    // 1. Build. `wallet_buildTransaction` takes arbitrary calldata and computes
    //    nonce and gas, exactly as for a transfer.
    let args = serde_json::json!({
        "from": from,
        "to": to,
        "value": format!("0x{value_wei:x}"),
        "data": hex0x(data),
    });
    let built = backend
        .call_with_timeout(
            "wallet_buildTransaction",
            serde_json::json!([chain_id, args.to_string()]),
            crate::ens::BACKEND_CALL_TIMEOUT,
        )
        .await?;
    let message = built
        .get("messageToSign")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::backend("backend returned no hash to sign"))?
        .to_string();
    let tx_args = built
        .get("txArgs")
        .cloned()
        .ok_or_else(|| AppError::backend("backend returned no transaction arguments"))?;

    // 2. Sign.
    let signature = backend
        .call_with_timeout(
            "wallet_signMessage",
            serde_json::json!([message, from, password]),
            crate::ens::BACKEND_CALL_TIMEOUT,
        )
        .await?
        .as_str()
        .ok_or_else(|| AppError::backend("backend returned no signature"))?
        .to_string();

    // 3. Send. The signature goes without `0x`: status-go parses it with
    //    `hex.DecodeString`, which rejects the prefix.
    let sent = backend
        .call_with_timeout(
            "wallet_sendTransactionWithSignature",
            serde_json::json!([
                chain_id,
                "WalletTransfer",
                tx_args.to_string(),
                strip_hex_prefix(&signature)
            ]),
            crate::ens::BACKEND_CALL_TIMEOUT,
        )
        .await?;
    let hash = sent.as_str().unwrap_or_default().to_string();
    if hash.is_empty() {
        return Err(AppError::backend("backend returned no transaction hash"));
    }
    Ok(hash)
}

/// Prepares a purchase: validates the name, reuses a saved secret when it is
/// still valid, and computes the commitment.
///
/// # Errors
/// `Config` for an unsupported chain, a bad name, owner or term; `Network` when
/// the commitment cannot be read.
pub async fn prepare(chain_id: u64, owner: &str, input: &str, years: u32) -> AppResult<Purchase> {
    if chain_id != CHAIN_MAINNET {
        return Err(AppError::config(
            "имена .eth поддерживаются только в mainnet",
        ));
    }
    if !is_address(owner) {
        return Err(AppError::config("invalid wallet address"));
    }
    if years == 0 || years > 10 {
        return Err(AppError::config("срок аренды: от 1 до 10 лет"));
    }
    let label = label_of(input)?;
    let duration = years as u64 * SECONDS_PER_YEAR;

    let saved = load_state(chain_id, &label)
        .filter(|s| s.owner.eq_ignore_ascii_case(owner) && s.duration == duration)
        .and_then(|s| {
            let secret = bytes32_word(&s.secret).ok()?;
            let commitment = bytes32_word(&s.commitment).ok()?;
            Some((secret, commitment))
        });
    let (secret, saved_commitment) = match saved {
        Some((secret, commitment)) => (secret, commitment),
        None => (fresh_secret(), [0u8; 32]),
    };

    let registration = Registration {
        label: label.clone(),
        owner: owner.to_string(),
        duration,
        secret,
        reverse: false,
    };
    let commitment = if saved_commitment != [0u8; 32] {
        saved_commitment
    } else {
        let answer = eth_call(
            chain_id,
            CONTROLLER,
            &calldata_make_commitment(&registration)?,
        )
        .await?;
        let mut commitment = [0u8; 32];
        commitment.copy_from_slice(first_word(&answer)?);
        commitment
    };
    let committed =
        saved_commitment != [0u8; 32] && commitment_age(chain_id, &commitment).await? > 0;
    Ok(Purchase {
        registration,
        commitment,
        committed,
    })
}

/// How long ago the commitment was made, in seconds; zero when it is not on chain.
///
/// # Errors
/// `Network` when the controller cannot be read.
pub async fn commitment_age(chain_id: u64, commitment: &[u8; 32]) -> AppResult<u64> {
    let answer = eth_call(chain_id, CONTROLLER, &calldata_commitments(commitment)).await?;
    Ok(decode_u128(&answer)? as u64)
}

/// Sends `commit(commitment)` and remembers the secret.
///
/// # Errors
/// `Config`/`Backend` from the send; `Io` when the state cannot be written.
pub async fn commit(chain_id: u64, purchase: &Purchase, password: &str) -> AppResult<String> {
    let data = calldata_commit(&purchase.commitment);
    let hash = send_contract_call(
        chain_id,
        &purchase.registration.owner,
        CONTROLLER,
        0,
        &data,
        password,
    )
    .await?;
    save_state(&CommitState {
        name: purchase.registration.label.clone(),
        owner: purchase.registration.owner.clone(),
        secret: hex0x(&purchase.registration.secret),
        commitment: hex0x(&purchase.commitment),
        duration: purchase.registration.duration,
        chain_id,
        updated: now_secs(),
    })?;
    Ok(hash)
}

/// Sends `register(...)` with the rent as value.
///
/// The price and availability are read again immediately before the
/// transaction: the wait between the two steps is a minute at least, and the
/// name may be taken meanwhile. Nothing is sent when the name is gone, and
/// nothing is sent for more than `max_rent` — the price the user approved.
/// The commit state is kept until the transaction is confirmed: the caller
/// clears it with [`clear_commit_state`] after a successful receipt, so a
/// reverted or dropped `register` can still be retried with the same secret.
///
/// # Errors
/// `Config` when the name is taken or the price is above `max_rent`; `Network`
/// when the reads fail; `Backend` from the send.
pub async fn register(
    chain_id: u64,
    purchase: &Purchase,
    password: &str,
    max_rent: u128,
) -> AppResult<String> {
    let label = &purchase.registration.label;
    let available =
        decode_bool(&eth_call(chain_id, CONTROLLER, &calldata_available(label)).await?)?;
    if !available {
        return Err(AppError::config("имя занято — register не отправлен"));
    }
    let (base, premium) = decode_pair(
        &eth_call(
            chain_id,
            CONTROLLER,
            &calldata_rent_price(label, purchase.registration.duration),
        )
        .await?,
    )?;
    let rent = base + premium;
    if rent > max_rent {
        return Err(AppError::config(format!(
            "цена выросла: {rent} wei вместо одобренных {max_rent} wei — register не отправлен"
        )));
    }
    let data = calldata_register(&purchase.registration)?;
    let hash = send_contract_call(
        chain_id,
        &purchase.registration.owner,
        CONTROLLER,
        rent,
        &data,
        password,
    )
    .await?;
    Ok(hash)
}

/// Forgets the saved commit secret after `register` was confirmed on chain.
pub fn clear_commit_state(chain_id: u64, label: &str) {
    clear_state(chain_id, label);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipts_tell_pending_success_revert_and_garbage_apart() {
        assert_eq!(parse_receipt(&serde_json::Value::Null).unwrap(), None);
        let ok = serde_json::json!({"status": "0x1", "blockNumber": "0x10"});
        assert_eq!(
            parse_receipt(&ok).unwrap(),
            Some(TxOutcome::Confirmed { block: 16 })
        );
        let reverted = serde_json::json!({"status": "0x0", "blockNumber": "0x11"});
        assert_eq!(
            parse_receipt(&reverted).unwrap(),
            Some(TxOutcome::Reverted { block: 17 })
        );
        assert!(parse_receipt(&serde_json::json!({"blockNumber": "0x1"})).is_err());
        assert!(parse_receipt(&serde_json::json!({"status": "0x2"})).is_err());
    }

    #[tokio::test]
    async fn a_receipt_wait_without_a_forwarder_fails_at_once() {
        // No start / set_proxy in unit tests: the forwarder is not running.
        let started = tokio::time::Instant::now();
        let err = wait_for_receipt(CHAIN_MAINNET, "0xdead")
            .await
            .expect_err("no forwarder — no receipt");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "must not poll for 300 s without a forwarder, took {:?}",
            started.elapsed()
        );
        assert!(err.message.contains("RPC-форвардер"), "{}", err.message);
    }

    /// Reference values from `cast keccak "stauri"` and
    /// `cast sig "getAccountOwner(bytes32)"`: the encoding of the read the plugin
    /// makes must not drift from what the registrar expects.
    #[test]
    fn the_status_registrar_read_is_encoded_correctly() {
        let digest: [u8; 32] = Keccak256::digest(b"stauri").into();
        assert_eq!(
            hex(&digest),
            "acd5548f3e7320f96ad50312daeed096131c7a6f424802a0cc8821d89dcce57f"
        );
        let calldata = calldata_account_owner(&digest);
        assert_eq!(hex(&calldata[..4]), "aacffccf");
        assert_eq!(calldata.len(), 36, "selector and one word");
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn registration() -> Registration {
        Registration {
            label: "stauri".into(),
            owner: "0x000000000000000000000000000000000000dEaD".into(),
            duration: SECONDS_PER_YEAR,
            secret: [0x11; 32],
            reverse: false,
        }
    }

    #[test]
    fn labels_follow_the_script_rules() {
        assert_eq!(label_of("Stauri").unwrap(), "stauri");
        assert_eq!(label_of("stauri.eth").unwrap(), "stauri");
        assert!(label_of("ab").is_err());
        assert!(label_of("-abc").is_err());
        assert!(label_of("abc-").is_err());
        assert!(label_of("stauri_eth").is_err());
        assert!(label_of("stauri.eth.eth").is_err());
    }

    #[test]
    fn available_matches_cast() {
        assert_eq!(
            hex(&calldata_available("stauri")),
            "aeb8ce9b0000000000000000000000000000000000000000000000000000000000000020\
             0000000000000000000000000000000000000000000000000000000000000006\
             7374617572690000000000000000000000000000000000000000000000000000"
                .replace(char::is_whitespace, "")
        );
    }

    #[test]
    fn rent_price_matches_cast() {
        assert_eq!(
            hex(&calldata_rent_price("stauri", SECONDS_PER_YEAR)),
            "83e7f6ff0000000000000000000000000000000000000000000000000000000000000040\
             0000000000000000000000000000000000000000000000000000000001e13380\
             0000000000000000000000000000000000000000000000000000000000000006\
             7374617572690000000000000000000000000000000000000000000000000000"
                .replace(char::is_whitespace, "")
        );
    }

    #[test]
    fn make_commitment_matches_cast() {
        assert_eq!(
            hex(&calldata_make_commitment(&registration()).unwrap()),
            "cf7d6e010000000000000000000000000000000000000000000000000000000000000020\
             0000000000000000000000000000000000000000000000000000000000000100\
             000000000000000000000000000000000000000000000000000000000000dead\
             0000000000000000000000000000000000000000000000000000000001e13380\
             1111111111111111111111111111111111111111111111111111111111111111\
             0000000000000000000000000000000000000000000000000000000000000000\
             0000000000000000000000000000000000000000000000000000000000000140\
             0000000000000000000000000000000000000000000000000000000000000000\
             0000000000000000000000000000000000000000000000000000000000000000\
             0000000000000000000000000000000000000000000000000000000000000006\
             7374617572690000000000000000000000000000000000000000000000000000\
             0000000000000000000000000000000000000000000000000000000000000000"
                .replace(char::is_whitespace, "")
        );
    }

    #[test]
    fn register_matches_cast() {
        let calldata = calldata_register(&registration()).unwrap();
        // Only the selector is checked here: the tuple is the one the
        // commitment test covers byte for byte, and `cast` produced the same
        // layout for both.
        assert_eq!(hex(&calldata[..4]), "ef9c8805");
        assert_eq!(calldata.len(), 4 + 32 + 8 * 32 + 64 + 32);
    }

    #[test]
    fn commit_and_reads_match_cast() {
        assert_eq!(
            hex(&calldata_commit(&[0x22; 32])),
            format!("f14fcbc8{}", "22".repeat(32))
        );
        assert_eq!(
            hex(&calldata_controllers(CONTROLLER).unwrap()),
            "da8c229e000000000000000000000000253553366da8546fc250f225fe3d25d0c782303b"
        );
        assert_eq!(hex(&calldata_min_commitment_age()), "8d839ffe");
        assert_eq!(
            hex(&calldata_owner(&[0xab; 32])),
            format!("02571be3{}", "ab".repeat(32))
        );
    }

    #[test]
    fn answers_decode() {
        let mut yes = vec![0u8; 32];
        yes[31] = 1;
        assert!(decode_bool(&yes).unwrap());
        assert!(!decode_bool(&[0u8; 32]).unwrap());
        let mut pair = Vec::new();
        pair.extend(word(5));
        pair.extend(word(7));
        assert_eq!(decode_pair(&pair).unwrap(), (5, 7));
        let address =
            decode_address(&address_word("0x000000000000000000000000000000000000dEaD").unwrap())
                .unwrap();
        assert_eq!(address, "0x000000000000000000000000000000000000dead");
        assert!(decode_u128(&[0u8; 16]).is_err());
        assert!(decode_pair(&[0u8; 40]).is_err());
    }

    #[test]
    fn commitments_matches_cast() {
        assert_eq!(
            hex(&calldata_commitments(&[0x33; 32])),
            format!("839df945{}", "33".repeat(32))
        );
    }

    #[test]
    fn the_commitment_state_round_trips_and_stays_private() {
        let dir = std::env::temp_dir().join(format!("stauri-ens-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = CommitState {
            name: "stauri".into(),
            owner: "0x000000000000000000000000000000000000dEaD".into(),
            secret: format!("0x{}", "11".repeat(32)),
            commitment: format!("0x{}", "22".repeat(32)),
            duration: SECONDS_PER_YEAR,
            chain_id: 1,
            updated: 7,
        };
        save_state_at(&dir, &state).unwrap();
        let loaded = load_state_at(&dir, 1, "stauri").expect("state is there");
        assert_eq!(loaded.secret, state.secret);
        assert_eq!(loaded.commitment, state.commitment);
        assert_eq!(loaded.duration, SECONDS_PER_YEAR);
        assert!(load_state_at(&dir, 1, "other").is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("1-stauri.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "the secret file must stay private");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_node_is_the_namehash_of_the_eth_name() {
        let node = node_for("stauri");
        let hex: String = node.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "a70539acfb192174d35df5fd31ee353b5e979e89c0aad4f6a53a04912fada976"
        );
    }
}
