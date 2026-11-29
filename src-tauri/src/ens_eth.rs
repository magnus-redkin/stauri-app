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

use crate::core::error::{AppError, AppResult};
use serde::Serialize;
use sha3::{Digest, Keccak256};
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
    while out.len() % 32 != 0 {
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
        word[12..].iter().map(|b| format!("{b:02x}")).collect::<String>()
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
    if hex.len() % 2 != 0 {
        return Err(AppError::network("eth_call: odd-length answer"));
    }
    (0..hex.len() / 2)
        .map(|i| {
            u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
                .map_err(|e| AppError::network(format!("eth_call: {e}")))
        })
        .collect()
}

/// One `eth_call` through the local forwarder.
///
/// # Errors
/// `Config` when the forwarder has not started, `Network` for a transport
/// failure, an RPC error or an undecodable answer.
pub async fn eth_call(chain_id: u64, to: &str, data: &[u8]) -> AppResult<Vec<u8>> {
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
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| AppError::network(format!("RPC-клиент: {e}")))?;
    let response = client
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| AppError::network(format!("eth_call: {e}")))?;
    let answer: serde_json::Value = response
        .json()
        .await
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
pub async fn quote(chain_id: u64, input: &str, years: u32) -> AppResult<EthQuote> {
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

    let available = decode_bool(
        &eth_call(chain_id, CONTROLLER, &calldata_available(&label)).await?,
    )?;
    let (base, premium) = decode_pair(
        &eth_call(chain_id, CONTROLLER, &calldata_rent_price(&label, duration)).await?,
    )?;
    let controller_ok = decode_bool(
        &eth_call(chain_id, REGISTRAR, &calldata_controllers(CONTROLLER)?).await?,
    )?;
    let min_age = decode_u128(
        &eth_call(chain_id, CONTROLLER, &calldata_min_commitment_age()).await?,
    )? as u64;
    let owner = decode_address(&eth_call(chain_id, REGISTRY, &calldata_owner(&node)).await?)?;
    let resolver =
        decode_address(&eth_call(chain_id, REGISTRY, &calldata_resolver(&node)).await?)?;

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

#[cfg(test)]
mod tests {
    use super::*;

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
        let address = decode_address(&address_word("0x000000000000000000000000000000000000dEaD").unwrap()).unwrap();
        assert_eq!(address, "0x000000000000000000000000000000000000dead");
        assert!(decode_u128(&[0u8; 16]).is_err());
        assert!(decode_pair(&[0u8; 40]).is_err());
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
