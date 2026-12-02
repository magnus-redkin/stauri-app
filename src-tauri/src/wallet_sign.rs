//! Signing requests from dApps: `personal_sign` and `eth_sendTransaction`.
//!
//! The rule is the same as for the connection itself: the page names the intent,
//! Stauri shows its own dialog with the account, the exact bytes and the fee,
//! and the user types the profile password there. The page never sees the
//! password and never names a signature; it gets back either the result or a
//! JSON-RPC error.
//!
//! Why the operation runs in [`answer`] rather than in the waiting task: a wrong
//! password must come back to the dialog so the user can retype it, and that is
//! only possible while the request still stands. A signature is produced exactly
//! once per password — a transaction that fails to send is reported to both
//! sides instead of being retried silently.
//!
//! ## What the key signs
//!
//! status-go's `wallet_signMessage` signs the bytes it is given, without hashing
//! (`transfer.SignMessage` calls `crypto.Sign(message[:], key)`). So
//! `personal_sign` hashes the message here, following EIP-191 version 0x45:
//!
//! ```text
//! keccak256("\x19Ethereum Signed Message:\n" + len(message) + message)
//! ```
//!
//! A transaction signs the hash `wallet_buildTransaction` returns, exactly as a
//! transfer does ([`crate::transfer`]): build, sign, send with the node's own
//! `txArgs` unchanged, so the signed transaction is the one the dialog showed.

use crate::core::backend::Backend;
use crate::core::error::{AppError, AppResult};
use serde::Serialize;
use serde_json::{Value, json};
use sha3::{Digest, Keccak256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a request waits for the password. Shorter than the connection
/// dialog: signing is a decision about bytes already on screen.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

/// Requests kept at once.
const MAX_PENDING: usize = 3;

/// How the decline answer travels back from the dialog.
pub const REJECTED: &str = "user rejected the request";

/// Fields of a dApp transaction that are passed to `wallet_buildTransaction`.
///
/// A whitelist, not a filter: status-go ignores unknown fields, so anything else
/// the page sends (`fromChainID`, `slippagePercentage`, tokens) would be silently
/// dropped anyway — better to drop it visibly here. `from` is added separately.
const TX_FIELDS: &[&str] = &[
    "to",
    "value",
    "data",
    "input",
    "gas",
    "gasPrice",
    "maxFeePerGas",
    "maxPriorityFeePerGas",
    "nonce",
];

/// A request waiting for the password.
struct SignRequest {
    id: String,
    origin: String,
    /// `personal_sign`, `eth_sendTransaction` or `eth_signTypedData_v4`.
    kind: &'static str,
    account: String,
    /// The digest the key signs: the EIP-191 hash or the transaction hash.
    hash: String,
    /// The `personal_sign` message as text, for the dialog. Empty for a transaction.
    message: String,
    chain_id: u64,
    to: String,
    value: String,
    /// Calldata as `0x…`, empty when there is none.
    data: String,
    /// Fee in wei, from the built transaction.
    fee: String,
    created_at: u64,
    /// The node's own transaction arguments, sent back unchanged when signing.
    tx_args: Option<Value>,
    /// The typed data exactly as the page sent it. Signed by status-go, which
    /// applies EIP-712 itself — re-serialising it here could change the bytes
    /// that are hashed, and the user would approve something else.
    typed: Option<String>,
    /// The rendered summary shown in the dialog.
    typed_view: Option<TypedView>,
}

/// One line of the EIP-712 summary.
#[derive(Debug, Clone, Serialize)]
pub struct TypedRow {
    pub label: String,
    pub value: String,
    /// Nesting level: 0 for a field of the primary type, more for structs.
    pub depth: u8,
}

/// What the dialog shows for `eth_signTypedData_v4`.
///
/// Built from the structure itself, field by field, with the types the page
/// declared. Nothing here comes from free-form text the page could write: a
/// wallet that renders "Approve 10 USDC" the way the dApp spells it can be
/// talked into any sentence.
#[derive(Debug, Clone, Serialize)]
pub struct TypedView {
    pub primary_type: String,
    /// Domain: name, version, chain, verifying contract.
    pub domain: Vec<TypedRow>,
    pub fields: Vec<TypedRow>,
    /// True when the structure names a chain other than the active one.
    pub chain_mismatch: bool,
}

/// A queued request and the channel its answer travels on.
struct Pending {
    request: SignRequest,
    answer: tokio::sync::oneshot::Sender<Result<String, String>>,
}

/// What the signing dialog shows.
#[derive(Debug, Clone, Serialize)]
pub struct SignView {
    pub id: String,
    pub origin: String,
    pub kind: String,
    pub account: String,
    pub message: String,
    pub chain_id: u64,
    pub to: String,
    pub value: String,
    pub data: String,
    pub fee: String,
    pub created_at: u64,
    pub typed: Option<TypedView>,
}

impl From<&SignRequest> for SignView {
    fn from(request: &SignRequest) -> Self {
        Self {
            id: request.id.clone(),
            origin: request.origin.clone(),
            kind: request.kind.to_string(),
            account: request.account.clone(),
            message: request.message.clone(),
            chain_id: request.chain_id,
            to: request.to.clone(),
            value: request.value.clone(),
            data: request.data.clone(),
            fee: request.fee.clone(),
            created_at: request.created_at,
            typed: request.typed_view.clone(),
        }
    }
}

static PENDING: OnceLock<Mutex<HashMap<String, Pending>>> = OnceLock::new();
static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();

fn pending() -> &'static Mutex<HashMap<String, Pending>> {
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn next_id() -> String {
    let counter = COUNTER.get_or_init(|| Mutex::new(0));
    let mut counter = counter.lock().unwrap();
    *counter += 1;
    format!("s-{}-{}", now_secs(), *counter)
}

// ---------- Parsing ----------

/// EIP-191 version 0x45: the digest `personal_sign` signs.
pub fn eip191_hash(message: &[u8]) -> [u8; 32] {
    let mut hasher = Keccak256::new();
    hasher.update(b"\x19Ethereum Signed Message:\n");
    hasher.update(message.len().to_string().as_bytes());
    hasher.update(message);
    hasher.finalize().into()
}

fn hex(value: &[u8]) -> String {
    let mut out = String::with_capacity(2 + value.len() * 2);
    out.push_str("0x");
    for byte in value {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Decodes `0x…` hex; odd length or a non-hex digit is rejected.
fn hex_bytes(value: &str) -> Option<Vec<u8>> {
    let digits = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    if !digits.len().is_multiple_of(2) || digits.is_empty() {
        return None;
    }
    (0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(digits.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Bytes of a `personal_sign` payload.
///
/// The standard sends hex, and Remix does. A page that sends plain text instead
/// is not guessing at intent — signing the bytes it wrote is the only reading —
/// so UTF-8 is accepted and signed as is.
fn message_bytes(data: &str) -> Vec<u8> {
    if data.starts_with("0x") || data.starts_with("0X") {
        hex_bytes(data).unwrap_or_else(|| data.as_bytes().to_vec())
    } else {
        data.as_bytes().to_vec()
    }
}

/// Reads `[data, address]`, the order EIP-1193 defines for `personal_sign`.
///
/// Some older clients send `[address, data]`; the two are told apart by shape,
/// so both orders work and a call with two addresses (or none) is refused.
///
/// # Errors
/// `Config` for anything but two strings, one of which is an address and the
/// other a payload.
pub fn parse_personal_sign(params: &Value) -> AppResult<(String, Vec<u8>)> {
    let list = params
        .as_array()
        .ok_or_else(|| AppError::config("personal_sign: params must be a list"))?;
    let first = list
        .first()
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::config("personal_sign: data is required"))?;
    let second = list
        .get(1)
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::config("personal_sign: address is required"))?;

    let (data, address) = match (
        crate::router::is_address(first),
        crate::router::is_address(second),
    ) {
        (false, true) => (first, second),
        (true, false) => (second, first),
        _ => {
            return Err(AppError::config(
                "personal_sign: expected one address and one payload",
            ));
        }
    };
    Ok((address.to_string(), message_bytes(data)))
}

/// Builds the transaction arguments from the object a dApp sends.
///
/// # Errors
/// `Config` when the parameter is not an object with a valid `from` and `to`.
pub fn tx_args(params: &Value) -> AppResult<Value> {
    let object = params
        .as_array()
        .and_then(|a| a.first())
        .and_then(Value::as_object)
        .ok_or_else(|| AppError::config("eth_sendTransaction: a transaction object is required"))?;
    let from = object
        .get("from")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::config("eth_sendTransaction: from is required"))?;
    if !crate::router::is_address(from) {
        return Err(AppError::config(
            "eth_sendTransaction: invalid from address",
        ));
    }

    let mut args = serde_json::Map::new();
    args.insert("from".to_string(), json!(from));
    for field in TX_FIELDS {
        let Some(value) = object.get(*field) else {
            continue;
        };
        if *field == "to" {
            let to = value.as_str().unwrap_or_default();
            if !crate::router::is_address(to) {
                return Err(AppError::config("eth_sendTransaction: invalid to address"));
            }
        }
        args.insert((*field).to_string(), value.clone());
    }
    Ok(Value::Object(args))
}

// ---------- EIP-712 ----------

/// Rows a summary may hold: a dialog that needs scrolling to see the amount is
/// not a summary any more.
const MAX_ROWS: usize = 60;
/// Nesting the summary expands; deeper structs are shown as their type name.
const MAX_DEPTH: u8 = 3;

fn row(label: &str, value: String, depth: u8) -> TypedRow {
    TypedRow {
        label: label.to_string(),
        value,
        depth,
    }
}

/// `Order[]` → `Order`; `None` for a plain type.
fn element_type(ty: &str) -> Option<&str> {
    let end = ty.find('[')?;
    Some(&ty[..end])
}

/// One value as it reads on screen, without the JSON quotes.
fn primitive(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn render_struct(
    types: &serde_json::Map<String, Value>,
    name: &str,
    value: &Value,
    depth: u8,
    out: &mut Vec<TypedRow>,
) {
    let Some(fields) = types.get(name).and_then(Value::as_array) else {
        return;
    };
    for field in fields {
        if out.len() >= MAX_ROWS {
            return;
        }
        let label = field.get("name").and_then(Value::as_str).unwrap_or("?");
        let ty = field.get("type").and_then(Value::as_str).unwrap_or("?");
        let Some(field_value) = value.get(label) else {
            continue;
        };
        render_field(types, label, ty, field_value, depth, out);
    }
}

fn render_field(
    types: &serde_json::Map<String, Value>,
    label: &str,
    ty: &str,
    value: &Value,
    depth: u8,
    out: &mut Vec<TypedRow>,
) {
    // An array: its length and, for structs, the items one level down.
    if let Some(inner) = element_type(ty) {
        let items = value.as_array().cloned().unwrap_or_default();
        if types.contains_key(inner) {
            out.push(row(label, format!("{} item(s)", items.len()), depth));
            if depth < MAX_DEPTH {
                for (index, item) in items.iter().take(3).enumerate() {
                    out.push(row(&format!("[{index}]"), String::new(), depth + 1));
                    render_struct(types, inner, item, depth + 2, out);
                    if out.len() >= MAX_ROWS {
                        return;
                    }
                }
            }
        } else {
            let joined: Vec<String> = items.iter().map(primitive).collect();
            out.push(row(label, joined.join(", "), depth));
        }
        return;
    }
    // A nested struct: its own field is a heading, the fields follow indented.
    if types.contains_key(ty) {
        out.push(row(label, format!("({ty})"), depth));
        if depth < MAX_DEPTH {
            render_struct(types, ty, value, depth + 1, out);
        } else {
            out.push(row(label, format!("{ty} — not expanded"), depth + 1));
        }
        return;
    }
    out.push(row(label, primitive(value), depth));
}

/// Parses `eth_signTypedData_v4` params into the address, the JSON to sign and
/// the summary to show.
///
/// The JSON is kept exactly as received: status-go hashes it with the
/// go-ethereum EIP-712 implementation, and re-serialising it here could change
/// the bytes that are signed while the dialog shows something else.
///
/// # Errors
/// `Config` when the params are not `[address, typedData]`, the typed data is
/// not an object or a JSON string, or `types`, `primaryType` or `message` is
/// missing.
pub fn parse_typed_data(
    params: &Value,
    active_chain: u64,
) -> AppResult<(String, String, TypedView)> {
    let list = params
        .as_array()
        .ok_or_else(|| AppError::config("eth_signTypedData_v4: params must be a list"))?;
    let address = list
        .first()
        .and_then(Value::as_str)
        .filter(|a| crate::router::is_address(a))
        .ok_or_else(|| AppError::config("eth_signTypedData_v4: an address is required"))?;
    let raw = list
        .get(1)
        .ok_or_else(|| AppError::config("eth_signTypedData_v4: typed data is required"))?;
    let (json, data) = match raw {
        Value::String(text) => {
            let parsed: Value = serde_json::from_str(text)
                .map_err(|e| AppError::config(format!("typed data: {e}")))?;
            (text.clone(), parsed)
        }
        Value::Object(_) => (raw.to_string(), raw.clone()),
        _ => {
            return Err(AppError::config(
                "eth_signTypedData_v4: typed data must be an object or a JSON string",
            ));
        }
    };
    let view = typed_view(&data, active_chain)?;
    Ok((address.to_string(), json, view))
}

fn typed_view(data: &Value, active_chain: u64) -> AppResult<TypedView> {
    let types = data
        .get("types")
        .and_then(Value::as_object)
        .ok_or_else(|| AppError::config("typed data: types is required"))?;
    let primary = data
        .get("primaryType")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::config("typed data: primaryType is required"))?;
    let message = data
        .get("message")
        .and_then(Value::as_object)
        .ok_or_else(|| AppError::config("typed data: message is required"))?;
    if !types.contains_key(primary) {
        return Err(AppError::config(format!(
            "typed data: type {primary} is not declared"
        )));
    }

    let mut fields = Vec::new();
    render_struct(
        types,
        primary,
        &Value::Object(message.clone()),
        0,
        &mut fields,
    );

    let mut domain = Vec::new();
    let mut chain_mismatch = false;
    if let Some(object) = data.get("domain").and_then(Value::as_object) {
        for (key, label) in [
            ("name", "Name"),
            ("version", "Version"),
            ("chainId", "Chain"),
            ("verifyingContract", "Contract"),
            ("salt", "Salt"),
        ] {
            let Some(value) = object.get(key) else {
                continue;
            };
            if key == "chainId" {
                let stated = value
                    .as_u64()
                    .or_else(|| value.as_str().and_then(|s| s.parse().ok()));
                if let Some(stated) = stated {
                    chain_mismatch = stated != active_chain;
                }
            }
            domain.push(row(label, primitive(value), 0));
        }
    }

    Ok(TypedView {
        primary_type: primary.to_string(),
        domain,
        fields,
        chain_mismatch,
    })
}

/// A hex quantity as a number; `0` when the node did not fill the field.
fn hex_u128(value: Option<&Value>) -> u128 {
    value
        .and_then(Value::as_str)
        .and_then(|s| u128::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0)
}

fn strip_hex_prefix(value: &str) -> &str {
    value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value)
}

fn error(code: i64, message: impl Into<String>) -> Value {
    json!({ "error": { "code": code, "message": message.into() } })
}

/// Handles `eth_signTypedData_v4`: a structure the page defines, signed by the
/// profile key after the same password step as every other signature.
pub async fn typed_data(origin: &str, chain_id: u64, account: &str, params: &Value) -> Value {
    let (address, json, view) = match parse_typed_data(params, chain_id) {
        Ok(parsed) => parsed,
        Err(e) => return error(-32602, e.message),
    };
    if !address.eq_ignore_ascii_case(account) {
        return error(4100, "the page is not connected with this account");
    }
    let request = SignRequest {
        id: next_id(),
        origin: origin.to_string(),
        kind: "eth_signTypedData_v4",
        account: account.to_string(),
        hash: String::new(),
        message: String::new(),
        chain_id,
        to: String::new(),
        value: String::new(),
        data: String::new(),
        fee: String::new(),
        created_at: now_secs(),
        tx_args: None,
        typed: Some(json),
        typed_view: Some(view),
    };
    match wait_for_password(request).await {
        Ok(signature) => Value::String(signature),
        Err(reason) if reason == REJECTED => error(4001, reason),
        Err(reason) => error(-32603, reason),
    }
}

// ---------- Queue ----------

/// Queues a request and waits for the dialog's answer.
///
/// # Errors
/// The string is the reason for the page: [`REJECTED`] for a decline, anything
/// else when the request expired or the signature failed.
async fn wait_for_password(request: SignRequest) -> Result<String, String> {
    let id = request.id.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut map = pending().lock().unwrap();
        if map.len() >= MAX_PENDING {
            return Err("too many signing requests are waiting".into());
        }
        tracing::info!(
            id = %id,
            origin = %request.origin,
            kind = request.kind,
            account = %request.account,
            "dApp signing request queued for the dialog"
        );
        map.insert(
            id.clone(),
            Pending {
                request,
                answer: tx,
            },
        );
    }
    let result = tokio::time::timeout(REQUEST_TIMEOUT, rx).await;
    pending().lock().unwrap().remove(&id);
    match result {
        Ok(Ok(Ok(value))) => Ok(value),
        Ok(Ok(Err(reason))) => Err(reason),
        Ok(Err(_)) => Err("the dialog went away".into()),
        Err(_) => {
            tracing::warn!(id = %id, "dApp signing request expired before an answer");
            Err("the request expired".into())
        }
    }
}

// ---------- Entry points used by `wallet_provider` ----------

/// Handles `personal_sign`. The account is the one granted to the origin.
pub async fn personal_sign(origin: &str, account: &str, params: &Value) -> Value {
    let (address, message) = match parse_personal_sign(params) {
        Ok(parsed) => parsed,
        Err(e) => return error(-32602, e.message),
    };
    if !address.eq_ignore_ascii_case(account) {
        return error(4100, "the page is not connected with this account");
    }
    let request = SignRequest {
        id: next_id(),
        origin: origin.to_string(),
        kind: "personal_sign",
        account: account.to_string(),
        hash: hex(&eip191_hash(&message)),
        message: String::from_utf8_lossy(&message).to_string(),
        chain_id: 0,
        to: String::new(),
        value: String::new(),
        data: String::new(),
        fee: String::new(),
        created_at: now_secs(),
        tx_args: None,
        typed: None,
        typed_view: None,
    };
    match wait_for_password(request).await {
        Ok(signature) => Value::String(signature),
        Err(reason) if reason == REJECTED => error(4001, reason),
        Err(reason) => error(-32603, reason),
    }
}

/// Handles `eth_sendTransaction`: build, ask for the password, sign, send.
pub async fn send_transaction(origin: &str, chain_id: u64, account: &str, params: &Value) -> Value {
    let args = match tx_args(params) {
        Ok(args) => args,
        Err(e) => return error(-32602, e.message),
    };
    let from = args
        .get("from")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if !from.eq_ignore_ascii_case(account) {
        return error(4100, "the page is not connected with this account");
    }

    // Built before the dialog: the fee shown there is the fee that will be
    // charged, and a transaction the node cannot assemble never reaches the
    // password prompt.
    let built = match Backend::new()
        .call(
            "wallet_buildTransaction",
            json!([chain_id, args.to_string()]),
        )
        .await
    {
        Ok(built) => built,
        Err(e) => return error(-32603, e.message),
    };
    let Some(hash) = built.get("messageToSign").and_then(Value::as_str) else {
        return error(-32603, "backend returned no hash to sign");
    };
    let Some(tx_args) = built.get("txArgs").cloned() else {
        return error(-32603, "backend returned no transaction arguments");
    };

    let gas = hex_u128(tx_args.get("gas"));
    let gas_price = hex_u128(tx_args.get("gasPrice"));
    let value = hex_u128(tx_args.get("value"));
    let data = tx_args
        .get("data")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let request = SignRequest {
        id: next_id(),
        origin: origin.to_string(),
        kind: "eth_sendTransaction",
        account: account.to_string(),
        hash: hash.to_string(),
        message: String::new(),
        chain_id,
        to: tx_args
            .get("to")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        value: value.to_string(),
        data,
        fee: gas.saturating_mul(gas_price).to_string(),
        created_at: now_secs(),
        tx_args: Some(tx_args),
        typed: None,
        typed_view: None,
    };
    match wait_for_password(request).await {
        Ok(tx_hash) => Value::String(tx_hash),
        Err(reason) if reason == REJECTED => error(4001, reason),
        Err(reason) => error(-32603, reason),
    }
}

/// Performs the operation with the password the user typed.
async fn execute(request: &SignRequest, password: &str) -> Result<String, String> {
    let backend = Backend::new();
    // EIP-712 is hashed by status-go from the JSON the page sent: the structure
    // the user approved and the bytes that are signed are then the same input,
    // not two renderings of it.
    if let Some(typed) = &request.typed {
        let signature = backend
            .call(
                "wallet_signTypedDataV4",
                json!([typed, request.account, password]),
            )
            .await
            .map_err(|e| e.message)?
            .as_str()
            .ok_or_else(|| "backend returned no signature".to_string())?
            .to_string();
        return Ok(signature);
    }
    let signature = backend
        .call(
            "wallet_signMessage",
            json!([request.hash, request.account, password]),
        )
        .await
        .map_err(|e| e.message)?
        .as_str()
        .ok_or_else(|| "backend returned no signature".to_string())?
        .to_string();

    let Some(args) = &request.tx_args else {
        return Ok(signature);
    };
    let sent = backend
        .call(
            "wallet_sendTransactionWithSignature",
            json!([
                request.chain_id,
                "WalletTransfer",
                args.to_string(),
                strip_hex_prefix(&signature)
            ]),
        )
        .await
        .map_err(|e| e.message)?;
    let tx_hash = sent.as_str().unwrap_or_default().to_string();
    if tx_hash.is_empty() {
        return Err("backend returned no transaction hash".into());
    }
    Ok(tx_hash)
}

// ---------- Commands ----------

/// Signing requests waiting for the user, oldest first.
#[tauri::command]
pub fn wallet_sign_pending<R: tauri::Runtime>(window: tauri::WebviewWindow<R>) -> Vec<SignView> {
    if window.label() != crate::wallet_provider::MAIN_LABEL {
        return Vec::new();
    }
    let mut view: Vec<SignView> = pending()
        .lock()
        .unwrap()
        .values()
        .map(|p| SignView::from(&p.request))
        .collect();
    view.sort_by_key(|v| v.created_at);
    view
}

/// Answers a signing request.
///
/// `password: None` declines. With a password the operation runs here: a wrong
/// password keeps the request open and returns the reason, so the dialog can
/// ask again; any other failure is final and also reaches the page.
///
/// # Errors
/// `Config` when the caller is not the application's window or the request is
/// gone; the signature failure itself when the password does not fit.
#[tauri::command]
pub async fn wallet_sign_answer<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    id: String,
    password: Option<String>,
) -> Result<String, String> {
    if window.label() != crate::wallet_provider::MAIN_LABEL {
        return Err("wallet_sign_answer: only the application window may answer".into());
    }
    let queued = pending().lock().unwrap().remove(&id);
    let Some(queued) = queued else {
        return Err("wallet_sign_answer: no such request".into());
    };
    let request = queued.request;

    let Some(password) = password else {
        let _ = queued.answer.send(Err(REJECTED.into()));
        return Ok(String::new());
    };
    if password.is_empty() {
        return Err("password is required".into());
    }

    match execute(&request, &password).await {
        Ok(result) => {
            let _ = queued.answer.send(Ok(result.clone()));
            tracing::info!(id = %id, origin = %request.origin, kind = request.kind, "dApp signing request answered");
            Ok(result)
        }
        Err(reason) => {
            // geth words a bad password as "could not decrypt key with given
            // password"; that is the one failure the user can fix, so the
            // request stays queued for another attempt.
            if reason.to_lowercase().contains("password") {
                tracing::info!(id = %id, "dApp signing request: wrong password");
                pending().lock().unwrap().insert(
                    id,
                    Pending {
                        request,
                        answer: queued.answer,
                    },
                );
                return Err(reason);
            }
            let _ = queued.answer.send(Err(reason.clone()));
            tracing::warn!(id = %id, error = %reason, "dApp signing request failed");
            Err(reason)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permit() -> Value {
        json!({
            "types": {
                "EIP712Domain": [
                    {"name": "name", "type": "string"},
                    {"name": "chainId", "type": "uint256"}
                ],
                "Permit": [
                    {"name": "owner", "type": "address"},
                    {"name": "spender", "type": "address"},
                    {"name": "value", "type": "uint256"},
                    {"name": "deadline", "type": "uint256"}
                ]
            },
            "primaryType": "Permit",
            "domain": {"name": "USD Coin", "version": "2", "chainId": 1,
                       "verifyingContract": "0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48"},
            "message": {"owner": "0x000000000000000000000000000000000000dEaD",
                        "spender": "0x000000000000000000000000000000000000bEEF",
                        "value": "1000000", "deadline": "1796000000"}
        })
    }

    #[test]
    fn typed_data_summarises_the_structure_it_was_given() {
        let address = "0x000000000000000000000000000000000000dEaD";
        let params = json!([address, permit()]);
        let (parsed, json, view) = parse_typed_data(&params, 1).unwrap();
        assert_eq!(parsed, address);
        assert!(json.contains("USD Coin"), "the JSON is kept for signing");
        assert_eq!(view.primary_type, "Permit");
        assert!(!view.chain_mismatch);
        let labels: Vec<&str> = view.fields.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, vec!["owner", "spender", "value", "deadline"]);
        assert_eq!(view.fields[2].value, "1000000", "numbers stay as declared");
        assert!(view.domain.iter().any(|r| r.label == "Contract"));
    }

    #[test]
    fn typed_data_accepts_a_json_string_and_flags_another_chain() {
        let text = permit().to_string();
        let params = json!(["0x000000000000000000000000000000000000dEaD", text]);
        let (_, _, view) = parse_typed_data(&params, 10).unwrap();
        assert!(view.chain_mismatch, "chainId 1 against the active 10");
    }

    #[test]
    fn typed_data_refuses_what_it_cannot_render() {
        let address = "0x000000000000000000000000000000000000dEaD";
        assert!(parse_typed_data(&json!([]), 1).is_err());
        assert!(parse_typed_data(&json!(["not-an-address", permit()]), 1).is_err());
        assert!(parse_typed_data(&json!([address]), 1).is_err());
        assert!(parse_typed_data(&json!([address, {"primaryType": "Permit"}]), 1).is_err());
        // A primary type the page never declared: the fields would be invented.
        assert!(
            parse_typed_data(
                &json!([address, {"types": {}, "primaryType": "Permit", "message": {}}]),
                1
            )
            .is_err()
        );
    }

    #[test]
    fn nested_structs_are_expanded_with_depth() {
        let data = json!({
            "types": {
                "Order": [
                    {"name": "maker", "type": "address"},
                    {"name": "details", "type": "Details"}
                ],
                "Details": [{"name": "amount", "type": "uint256"}]
            },
            "primaryType": "Order",
            "message": {"maker": "0xabc", "details": {"amount": "42"}}
        });
        let params = json!(["0x000000000000000000000000000000000000dEaD", data]);
        let (_, _, view) = parse_typed_data(&params, 1).unwrap();
        let amount = view
            .fields
            .iter()
            .find(|r| r.label == "amount")
            .expect("nested field is shown");
        assert_eq!(amount.value, "42");
        assert_eq!(amount.depth, 1);
    }

    #[test]
    fn eip191_hashes_the_standard_prefix() {
        // Vector computed with `cast keccak` for the EIP-191 encoding of
        // "Hello World" — the value every wallet produces for that message.
        assert_eq!(
            hex(&eip191_hash(b"Hello World")),
            "0xa1de988600a42c4b4ab089b619297c17d53cffae5d5120d82d8a92d0bb3b78f2"
        );
        // The length is decimal digits of the byte count, not of the hex string.
        assert_eq!(hex(&eip191_hash(b"")), {
            let mut hasher = Keccak256::new();
            hasher.update(b"\x19Ethereum Signed Message:\n0");
            hex(&hasher.finalize())
        });
    }

    #[test]
    fn personal_sign_accepts_both_param_orders() {
        let address = "0x000000000000000000000000000000000000dEaD";
        let data = "0x68656c6c6f";
        let (a, m) = parse_personal_sign(&json!([data, address])).unwrap();
        assert_eq!(a, address);
        assert_eq!(m, b"hello");
        let (a, m) = parse_personal_sign(&json!([address, data])).unwrap();
        assert_eq!(a, address);
        assert_eq!(m, b"hello");
    }

    #[test]
    fn personal_sign_refuses_what_it_cannot_read() {
        assert!(parse_personal_sign(&json!([])).is_err());
        assert!(parse_personal_sign(&json!(["0x1234"])).is_err());
        // Two addresses: which one is the payload is anyone's guess.
        assert!(
            parse_personal_sign(&json!([
                "0x000000000000000000000000000000000000dEaD",
                "0x000000000000000000000000000000000000bEEF"
            ]))
            .is_err()
        );
    }

    #[test]
    fn plain_text_signs_as_utf8() {
        assert_eq!(message_bytes("hello"), b"hello");
        assert_eq!(message_bytes("0x68656c6c6f"), b"hello");
        assert_eq!(message_bytes("0X68656C6C6F"), b"hello");
    }

    #[test]
    fn hex_decoder_is_strict() {
        assert_eq!(hex_bytes("0x0a0b").unwrap(), vec![0x0a, 0x0b]);
        assert!(hex_bytes("0x0").is_none(), "odd length");
        assert!(hex_bytes("0xzz").is_none(), "not hex");
        assert!(hex_bytes("0x").is_none(), "empty");
    }

    #[test]
    fn transaction_args_keep_only_known_fields() {
        let params = json!([{
            "from": "0x000000000000000000000000000000000000dEaD",
            "to": "0x000000000000000000000000000000000000bEEF",
            "value": "0x10",
            "data": "0xabcd",
            "gas": "0x5208",
            "chainId": "0x1",
            "fromToken": {"symbol": "SNT"}
        }]);
        let args = tx_args(&params).unwrap();
        assert_eq!(args["from"], "0x000000000000000000000000000000000000dEaD");
        assert_eq!(args["to"], "0x000000000000000000000000000000000000bEEF");
        assert_eq!(args["value"], "0x10");
        assert!(
            args.get("chainId").is_none(),
            "the active chain is ours to choose"
        );
        assert!(args.get("fromToken").is_none());
    }

    #[test]
    fn transaction_args_refuse_bad_addresses() {
        let good = "0x000000000000000000000000000000000000dEaD";
        assert!(tx_args(&json!([{"from": "not-a-address", "to": good}])).is_err());
        assert!(tx_args(&json!([{"from": good, "to": "0x12"}])).is_err());
        assert!(tx_args(&json!([{"to": good}])).is_err());
        assert!(tx_args(&json!([])).is_err());
    }

    #[test]
    fn fee_comes_from_the_built_transaction() {
        assert_eq!(hex_u128(Some(&json!("0x5208"))), 21000);
        assert_eq!(hex_u128(Some(&json!("0x0"))), 0);
        assert_eq!(hex_u128(None), 0);
    }

    #[test]
    fn a_decline_reaches_the_page_as_a_rejection() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let waiting = tokio::spawn(async {
                wait_for_password(SignRequest {
                    id: next_id(),
                    origin: "https://example.com".into(),
                    kind: "personal_sign",
                    account: "0xabc".into(),
                    hash: "0x00".into(),
                    message: "hi".into(),
                    chain_id: 0,
                    to: String::new(),
                    value: String::new(),
                    data: String::new(),
                    fee: String::new(),
                    created_at: now_secs(),
                    tx_args: None,
                    typed: None,
                    typed_view: None,
                })
                .await
            });
            for _ in 0..50 {
                if !pending().lock().unwrap().is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let id = pending()
                .lock()
                .unwrap()
                .keys()
                .next()
                .cloned()
                .expect("queued");
            let queued = pending().lock().unwrap().remove(&id).unwrap();
            queued.answer.send(Err(REJECTED.into())).unwrap();
            assert_eq!(waiting.await.unwrap().unwrap_err(), REJECTED);
            assert!(pending().lock().unwrap().is_empty());
        });
    }
}
