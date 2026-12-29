//! ENS purchases requested by dApps.
//!
//! A plugin cannot sign anything. It names the intent — "register this `.eth`
//! name for N years" — and nothing else: no address, no amount, no calldata.
//! The application shows its own confirmation with the account and the
//! password, and the two transactions (commit, wait, register) run here.
//!
//! The plugin polls [`status`] through `ens_request_status`; the password never
//! leaves this module and is dropped when the task ends.

use crate::core::backend::Backend;
use crate::core::error::{AppError, AppResult};
use crate::ens;
use crate::ens_eth;
use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Permission a dApp needs for every host function in this module.
pub const PERMISSION: &str = "wallet:ens-register";

/// `.eth` names live on mainnet; another deployment means another set of
/// addresses in [`ens_eth`].
pub const CHAIN: u64 = ens_eth::CHAIN_MAINNET;

/// The longest term the interface offers, in years.
pub const MAX_YEARS: u32 = 10;

/// Extra wait after `min_age` for the commitment (or its transaction) to be
/// seen by the controller, on top of the controller's own age requirement.
const COMMIT_WAIT_GRACE: Duration = Duration::from_secs(300);

/// A name under the ENS controller (`name.eth`): bought with ETH, locked for
/// the chosen term, paid up front.
pub const DOMAIN_ETH: &str = "eth";

/// A name under the Status registrar (`name.stateofus.eth`): bought with SNT
/// through the wallet Router, registered for a year at a time.
pub const DOMAIN_STATEFUS: &str = "stateofus";

/// A request as the confirmation dialog and the plugin see it.
#[derive(Debug, Clone, Serialize)]
pub struct EnsRequestView {
    pub id: String,
    /// Label only; the dialog appends `.eth`.
    pub name: String,
    pub years: u32,
    /// `awaiting`, `committing`, `waiting`, `registering`, `done`, `failed` or
    /// `cancelled`.
    pub state: String,
    /// `eth` or `stateofus`.
    pub domain: String,
    /// What the price is denominated in: `ETH` or `SNT`.
    pub currency: String,
    pub account: String,
    /// The last transaction hash: the register one once it is sent, the commit
    /// one while waiting.
    pub tx: String,
    pub error: String,
    /// Unix seconds when `register` may be sent; zero before the commit.
    pub ready_at: u64,
    pub created_at: u64,
}

#[derive(Debug, Clone)]
struct EnsRequest {
    id: String,
    name: String,
    years: u32,
    state: String,
    domain: String,
    account: String,
    tx: String,
    error: String,
    ready_at: u64,
    created_at: u64,
}

static REQUESTS: OnceLock<Mutex<Vec<EnsRequest>>> = OnceLock::new();
static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();

fn requests() -> &'static Mutex<Vec<EnsRequest>> {
    REQUESTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn new_id() -> String {
    let counter = COUNTER.get_or_init(|| Mutex::new(0));
    let mut counter = counter.lock().unwrap();
    *counter += 1;
    format!("ens-{}-{}", now(), *counter)
}

fn view(request: &EnsRequest) -> EnsRequestView {
    EnsRequestView {
        id: request.id.clone(),
        name: request.name.clone(),
        years: request.years,
        state: request.state.clone(),
        domain: request.domain.clone(),
        currency: if request.domain == DOMAIN_STATEFUS {
            "SNT".to_string()
        } else {
            "ETH".to_string()
        },
        account: request.account.clone(),
        tx: request.tx.clone(),
        error: request.error.clone(),
        ready_at: request.ready_at,
        created_at: request.created_at,
    }
}

fn update(id: &str, change: impl FnOnce(&mut EnsRequest)) {
    if let Ok(mut list) = requests().lock()
        && let Some(request) = list.iter_mut().find(|r| r.id == id)
    {
        change(request);
    }
}

/// Queues a request. The name is validated here, so a broken one never reaches
/// the dialog.
///
/// # Errors
/// `Config` for a bad name or term.
pub fn create(name: &str, years: u32, domain: &str) -> AppResult<String> {
    let domain = match domain {
        DOMAIN_STATEFUS => DOMAIN_STATEFUS,
        DOMAIN_ETH | "" => DOMAIN_ETH,
        other => {
            return Err(AppError::config(format!(
                "неизвестный домен имени: {other}"
            )));
        }
    };
    // The two registrars have different rules, and each is checked by its own
    // validator: a name that passes one may be refused by the other.
    let name = if domain == DOMAIN_STATEFUS {
        ens::validate_username(name)?;
        name.trim().to_string()
    } else {
        ens_eth::label_of(name)?
    };
    // The Status registrar registers for a year at a time; the term is the
    // controller's own parameter and means nothing there.
    let years = if domain == DOMAIN_STATEFUS { 1 } else { years };
    if years == 0 || years > MAX_YEARS {
        return Err(AppError::config("срок аренды: от 1 до 10 лет"));
    }
    let id = new_id();
    requests().lock().unwrap().push(EnsRequest {
        id: id.clone(),
        name,
        years,
        state: "awaiting".into(),
        domain: domain.to_string(),
        account: String::new(),
        tx: String::new(),
        error: String::new(),
        ready_at: 0,
        created_at: now(),
    });
    Ok(id)
}

/// Requests waiting for confirmation; one older than half an hour is dropped.
pub fn list() -> Vec<EnsRequestView> {
    let mut list = requests().lock().unwrap();
    list.retain(|r| r.state != "awaiting" || now().saturating_sub(r.created_at) < 30 * 60);
    list.iter()
        .filter(|r| r.state == "awaiting")
        .map(view)
        .collect()
}

/// One request by id.
pub fn status(id: &str) -> Option<EnsRequestView> {
    requests()
        .lock()
        .ok()?
        .iter()
        .find(|r| r.id == id)
        .map(view)
}

/// Cancels a request that has not been confirmed. A committed purchase cannot
/// be cancelled here: gas is already spent, and the retry path picks the
/// commitment up again.
///
/// # Errors
/// `Config` when the request is unknown or not awaiting.
pub fn cancel(id: &str) -> AppResult<()> {
    let mut list = requests().lock().unwrap();
    let request = list
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or_else(|| AppError::config("запрос не найден"))?;
    if request.state != "awaiting" {
        return Err(AppError::config("запрос уже выполняется"));
    }
    request.state = "cancelled".into();
    Ok(())
}

/// The state a request enters as soon as it is confirmed, per domain.
///
/// `.eth` starts with a commitment — the first transaction, and the one whose
/// hash the dialog will show. `.stateofus.eth` has no commitment at all: it
/// reads the price and the route first, and reporting "committing" for that
/// phase told the user a transaction was on its way when none had been built.
pub fn initial_state(domain: &str) -> &'static str {
    if domain == DOMAIN_STATEFUS {
        "checking"
    } else {
        "committing"
    }
}

/// Runs a confirmed request: quote, commit, wait, register.
///
/// # Errors
/// `Config` for an invalid account, an empty password or a request that is not
/// awaiting; the flow itself reports failures through [`status`].
pub fn confirm(id: &str, account: &str, password: &str) -> AppResult<()> {
    if !crate::router::is_address(account) {
        return Err(AppError::config("invalid wallet address"));
    }
    if password.is_empty() {
        return Err(AppError::config("password is required"));
    }
    let (name, years) = {
        let mut list = requests().lock().unwrap();
        let request = list
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| AppError::config("запрос не найден"))?;
        if request.state != "awaiting" {
            return Err(AppError::config("запрос уже выполняется"));
        }
        request.state = initial_state(&request.domain).to_string();
        request.account = account.to_string();
        (request.name.clone(), request.years)
    };
    let id = id.to_string();
    let account = account.to_string();
    let password = password.to_string();
    tauri::async_runtime::spawn(async move {
        run(id, name, years, account, password).await;
    });
    Ok(())
}

fn fail(id: &str, message: String) {
    update(id, |r| {
        r.state = "failed".into();
        r.error = message;
    });
}

async fn run(id: String, name: String, years: u32, account: String, password: String) {
    let domain = status(&id).map(|r| r.domain).unwrap_or_default();
    if domain == DOMAIN_STATEFUS {
        return run_stateofus(id, name, account, password).await;
    }
    let quote = match ens_eth::quote(CHAIN, &name, years).await {
        Ok(quote) => quote,
        Err(e) => return fail(&id, e.message),
    };
    if !quote.available {
        return fail(&id, "имя занято".into());
    }
    if !quote.controller_ok {
        // Not our failure and not fixable by the user: the controller is not
        // authorized in BaseRegistrar, and every client is refused by the
        // contract itself.
        return fail(
            &id,
            "регистратор не авторизует контроллер: register() отвергается в контракте".into(),
        );
    }
    let purchase = match ens_eth::prepare(CHAIN, &account, &name, years).await {
        Ok(purchase) => purchase,
        Err(e) => return fail(&id, e.message),
    };

    update(&id, |r| r.state = "waiting".into());
    if !purchase.committed {
        let tx = match ens_eth::commit(CHAIN, &purchase, &password).await {
            Ok(tx) => tx,
            Err(e) => return fail(&id, e.message),
        };
        update(&id, |r| r.tx = tx.clone());
        match ens_eth::wait_for_receipt(CHAIN, &tx).await {
            Ok(ens_eth::TxOutcome::Confirmed { .. }) => {}
            Ok(ens_eth::TxOutcome::Reverted { .. }) => {
                return fail(&id, "транзакция commit отклонена контрактом".into());
            }
            Err(e) => return fail(&id, e.message),
        }
    }

    // The window before `register` is the controller's: it counts the age of
    // the commitment from the block the commit was mined in, so the age is read
    // from the controller itself rather than from the local clock. A resumed
    // purchase (commitment saved earlier) may still have its commit pending.
    let deadline =
        tokio::time::Instant::now() + Duration::from_secs(quote.min_age) + COMMIT_WAIT_GRACE;
    loop {
        let age = ens_eth::commitment_age(CHAIN, &purchase.commitment)
            .await
            .unwrap_or(0);
        let left = quote.min_age.saturating_sub(age);
        update(&id, |r| r.ready_at = now() + left);
        if left == 0 {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            return fail(
                &id,
                format!(
                    "коммит не подтверждён контроллером за {} с — register не отправлен",
                    quote.min_age + COMMIT_WAIT_GRACE.as_secs()
                ),
            );
        }
        tokio::time::sleep(Duration::from_secs(left.min(5))).await;
    }

    update(&id, |r| r.state = "registering".into());
    let max_rent = quote.rent.parse::<u128>().unwrap_or(u128::MAX);
    let tx = match ens_eth::register(CHAIN, &purchase, &password, max_rent).await {
        Ok(tx) => tx,
        Err(e) => return fail(&id, e.message),
    };
    update(&id, |r| r.tx = tx.clone());
    match ens_eth::wait_for_receipt(CHAIN, &tx).await {
        Ok(ens_eth::TxOutcome::Confirmed { .. }) => {
            ens_eth::clear_commit_state(CHAIN, &purchase.registration.label);
            update(&id, |r| r.state = "done".into());
        }
        Ok(ens_eth::TxOutcome::Reverted { .. }) => {
            fail(&id, "транзакция register отклонена контрактом".into());
        }
        Err(e) => fail(&id, e.message),
    }
}

/// Registers `name.stateofus.eth`: quote, then the wallet Router, then the
/// profile row.
///
/// The price is read again before the transaction, exactly as the `.eth` path
/// does: the registrar decides the amount, and any other figure would be
/// rejected by the contract.
async fn run_stateofus(id: String, name: String, account: String, password: String) {
    let quote = match ens::get_ens_quote(CHAIN, account.clone(), name.clone()).await {
        Ok(quote) => quote,
        Err(e) => return fail(&id, e.message),
    };
    if !quote.available {
        return fail(&id, "имя занято".into());
    }
    update(&id, |r| r.state = "registering".into());
    let result = match ens::register_ens_name(ens::EnsRegisterRequest {
        chain_id: CHAIN,
        from: account,
        username: name,
        password,
    })
    .await
    {
        Ok(result) => result,
        Err(e) => return fail(&id, e.message),
    };
    update(&id, |r| r.tx = result.tx_hash.clone());

    // The profile row and the contact update follow a confirmed transaction,
    // not a sent one: a reverted registration must not leave the name in the
    // profile as if it belonged to the account.
    match ens_eth::wait_for_receipt(CHAIN, &result.tx_hash).await {
        Ok(ens_eth::TxOutcome::Confirmed { .. }) => {}
        Ok(ens_eth::TxOutcome::Reverted { .. }) => {
            return fail(&id, "транзакция регистрации отклонена контрактом".into());
        }
        Err(e) => return fail(&id, e.message),
    }

    // On chain is not the same as in the profile: `ens_getEnsUsernames` reads
    // its own table, and without this row the name is invisible to the app and
    // to contacts. Both writes are best effort — the transaction is confirmed,
    // and repeating it over a bookkeeping failure would cost real money.
    let backend = Backend::new();
    if let Err(e) = backend
        .call_with_timeout(
            "ens_add",
            serde_json::json!([CHAIN, result.full_name]),
            crate::ens::BACKEND_CALL_TIMEOUT,
        )
        .await
    {
        tracing::warn!(name = %result.full_name, error = %e.message, "ens: name not recorded in the profile");
    }
    if let Err(e) = backend
        .call_with_timeout(
            "wakuext_sendContactUpdates",
            serde_json::json!([result.full_name, "", "primary"]),
            crate::ens::BACKEND_CALL_TIMEOUT,
        )
        .await
    {
        tracing::warn!(name = %result.full_name, error = %e.message, "ens: contacts were not told about the name");
    }
    update(&id, |r| r.state = "done".into());
}

// ---------- Commands ----------

/// Requests waiting for the user's confirmation.
#[tauri::command]
pub fn ens_requests() -> Vec<EnsRequestView> {
    list()
}

/// Status of one request, for the plugin that created it.
#[tauri::command]
pub fn ens_request_status(id: String) -> Option<EnsRequestView> {
    status(&id)
}

/// Confirms a request: the account to register the name for, and the password.
///
/// # Errors
/// `Config` for a bad account, an empty password or a request that is not
/// awaiting.
#[tauri::command]
pub fn ens_confirm_request(id: String, account: String, password: String) -> AppResult<()> {
    confirm(&id, &account, &password)
}

/// Declines a request that is still awaiting confirmation.
///
/// # Errors
/// `Config` when the request is unknown or already running.
#[tauri::command]
pub fn ens_cancel_request(id: String) -> AppResult<()> {
    cancel(&id)
}

/// Price and registry state of a `.eth` name, for the confirmation dialog.
///
/// # Errors
/// As [`ens_eth::quote`].
#[tauri::command]
pub async fn get_ens_eth_quote(name: String, years: u32) -> AppResult<ens_eth::EthQuote> {
    ens_eth::quote(CHAIN, &name, years).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_queued_and_listed() {
        let id = create("stauri-test-queue", 1, DOMAIN_ETH).unwrap();
        assert!(list().iter().any(|r| r.id == id && r.state == "awaiting"));
        assert_eq!(status(&id).unwrap().years, 1);
        cancel(&id).unwrap();
        assert!(list().iter().all(|r| r.id != id));
        assert_eq!(status(&id).unwrap().state, "cancelled");
    }

    #[test]
    fn a_bad_name_or_term_is_refused() {
        assert!(create("ab", 1, DOMAIN_ETH).is_err());
        assert!(create("stauri", 0, DOMAIN_ETH).is_err());
        assert!(create("stauri", 11, DOMAIN_ETH).is_err());
        assert!(
            create("stauri", 1, "unknown").is_err(),
            "a domain the queue cannot register is refused, not guessed at"
        );
    }

    #[test]
    fn a_confirmed_request_starts_in_the_state_its_domain_has() {
        assert_eq!(initial_state(DOMAIN_ETH), "committing");
        assert_eq!(initial_state(DOMAIN_STATEFUS), "checking");
    }

    #[test]
    fn a_stateofus_request_is_quoted_in_snt_for_one_year() {
        let id = create("stauri-test-status", 5, DOMAIN_STATEFUS).unwrap();
        let view = status(&id).unwrap();
        assert_eq!(view.domain, DOMAIN_STATEFUS);
        assert_eq!(view.currency, "SNT");
        assert_eq!(view.years, 1, "the Status registrar takes a year at a time");
        cancel(&id).unwrap();
    }

    #[test]
    fn confirming_needs_an_address_and_a_password() {
        let id = create("stauri-test-confirm", 1, DOMAIN_ETH).unwrap();
        assert!(confirm(&id, "not-an-address", "pw").is_err());
        assert!(confirm(&id, "0x000000000000000000000000000000000000dEaD", "").is_err());
        // Still awaiting: the failed attempts changed nothing.
        assert_eq!(status(&id).unwrap().state, "awaiting");
        cancel(&id).unwrap();
    }

    #[test]
    fn an_unknown_request_has_no_status() {
        assert!(status("ens-does-not-exist").is_none());
    }
}
