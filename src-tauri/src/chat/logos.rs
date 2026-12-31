//! The Logos adapter of Messaging: the embedded `logos-chat` client.
//!
//! One client per signed-in Stauri profile. [`open_blocking`] derives the
//! database key from the profile password, opens the encrypted `chat.db` and the
//! application-side `app.db` in `<data>/logos/<network>/<keyUid>/`, starts the
//! embedded logos-delivery node and drains the client's events on a thread of its
//! own: received and delivered messages are recorded in `app.db`, the class of a
//! new conversation is remembered, and `chat-changed` goes to the interface.
//!
//! Everything in this module is synchronous (the `logos-chat` API is): the
//! Tauri commands in [`super`] run it on a blocking worker. A profile is one
//! installation with one address, the Logos identity being separate from the
//! Status profile — both formats are carried by one Stauri profile, each in its
//! own format.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use logos_account::{Account, AccountAddr, AccountProvider, ChatRead, ChatWrite};
use logos_account_log::Ed25519SigningKey;
use logos_chat::{
    ConversationClass, DbKey, Event, GroupMetadata, Installation, LogosChatClient, LogosConfig,
    P2pConfig, PendingInstallation, REGISTRY_ENDPOINT, SqliteStore, StorageConfig, open,
};
use logos_components::HttpAuthClient;
use message_store::{Direction, Message as StoredMsg, StoredMessage};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::logos_store::{AppStore, Conversation, now_ms};
use crate::chat::{Channel, ChannelKind, ChatBackend, Message, MessagesPage};
use crate::core::error::{AppError, AppResult};

/// Length of the Logos database key, bytes (AES-256).
const DB_KEY_LEN: usize = 32;
/// Salt prefix of the database-key derivation. Changing it changes every key.
const DB_KEY_SALT_PREFIX: &str = "stauri-logos-chat-v1";
/// Longest message text accepted from the interface, characters.
const MAX_MESSAGE_CHARS: usize = 10_000;

/// What the interface needs to know about the open Logos client.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LogosInfo {
    /// The Logos address of this installation (the "delivery address").
    pub address: String,
    /// The installation label (signer key) of this client.
    pub installation: String,
    /// Network preset of the embedded node (`logos.test` by default).
    pub preset: String,
    /// Directory holding `chat.db`, `app.db` and the node's `data/`.
    pub profile_dir: String,
}

struct Open {
    client: Mutex<LogosChatClient>,
    store: Arc<Mutex<AppStore>>,
    /// Class (`direct`/`group`) reported by `ConversationStarted` in this session.
    classes: Arc<Mutex<HashMap<String, String>>>,
    events: Option<std::thread::JoinHandle<()>>,
    info: LogosInfo,
    profile: crate::session::Session,
    /// Working directory of the process before the node took the profile directory.
    previous_cwd: PathBuf,
}

static STATE: OnceLock<Mutex<Option<Open>>> = OnceLock::new();

fn state() -> MutexGuard<'static, Option<Open>> {
    STATE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Salt of the database-key derivation: the first 16 bytes of
/// `sha256(prefix|network|keyUid)`. The key is the profile's and the network's:
/// the same password gives different database keys for different profiles.
fn db_key_salt(network: &str, key_uid: &str) -> [u8; 16] {
    let mut hasher = Sha256::new();
    hasher.update(DB_KEY_SALT_PREFIX.as_bytes());
    hasher.update(b"|");
    hasher.update(network.as_bytes());
    hasher.update(b"|");
    hasher.update(key_uid.as_bytes());
    let digest = hasher.finalize();
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&digest[..16]);
    salt
}

/// Derives the 32-byte `chat.db` key from the profile password.
///
/// Argon2id with the same cost as the PIN envelope (64 MiB, three passes). The
/// key never reaches a log and is wiped when the buffer goes out of scope.
fn derive_db_key(
    password: &str,
    network: &str,
    key_uid: &str,
) -> AppResult<Zeroizing<[u8; DB_KEY_LEN]>> {
    use argon2::{Algorithm, Argon2, Params, Version};

    let salt = db_key_salt(network, key_uid);
    let params = Params::new(64 * 1024, 3, 1, Some(DB_KEY_LEN))
        .map_err(|e| AppError::internal(format!("logos db key parameters: {e}")))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; DB_KEY_LEN]);
    argon
        .hash_password_into(password.as_bytes(), &salt, key.as_mut())
        .map_err(|e| AppError::internal(format!("logos db key: {e}")))?;
    Ok(key)
}

/// Class of a conversation from its protocol name, for conversations whose
/// class was not reported by a `ConversationStarted` event in this session.
///
/// In libchat a direct conversation looks like `DirectV1` to the initiator and
/// `GroupV1` to the peer, so `GroupV1` without shared metadata is direct. A
/// protocol this build does not know falls back to metadata: a group carries
/// its name and description, a direct conversation does not.
fn class_from_protocol(protocol: Option<&str>, has_metadata: bool) -> &'static str {
    match protocol {
        Some("DirectV1") => "direct",
        Some("GroupV1") => {
            if has_metadata {
                "group"
            } else {
                "direct"
            }
        }
        Some("GroupV3") | Some("GroupV2") => "group",
        _ if has_metadata => "group",
        _ => "direct",
    }
}

fn emit_changed(event: &str, convo_id: &str) {
    if let Some(handle) = crate::app_handle() {
        use tauri::Emitter;
        let payload = serde_json::json!({
            "backend": "logos",
            "event": event,
            "channel_id": convo_id,
        });
        if let Err(e) = handle.emit("chat-changed", payload) {
            tracing::warn!(error = %e, "cannot emit chat-changed");
        }
    }
}

/// The client's class map, the stored class, then the protocol heuristic.
fn class_of(
    client: &LogosChatClient,
    store: &AppStore,
    classes: &Mutex<HashMap<String, String>>,
    convo_id: &str,
) -> String {
    if let Some(class) = classes.lock().ok().and_then(|m| m.get(convo_id).cloned()) {
        return class;
    }
    if let Some(class) = store.class_of(convo_id).ok().flatten() {
        return class;
    }
    let protocol = client.convo_type(convo_id).ok();
    class_from_protocol(protocol, client.group_metadata(convo_id).is_ok()).to_string()
}

/// Reads what libchat reports about a conversation and stores it in `app.db`.
fn refresh_conversation(
    client: &LogosChatClient,
    store: &AppStore,
    classes: &Mutex<HashMap<String, String>>,
    convo_id: &str,
    class_hint: Option<&str>,
) -> Conversation {
    let protocol = client.convo_type(convo_id).ok().map(str::to_string);
    let class = match class_hint {
        Some(class) => class.to_string(),
        None => class_of(client, store, classes, convo_id),
    };
    let mut members: Vec<String> = client
        .participants(convo_id)
        .map(|set| set.into_iter().map(|account| account.to_string()).collect())
        .unwrap_or_default();
    members.sort();
    let (title, description) = if class == "group" {
        match client.group_metadata(convo_id) {
            Ok(meta) => (meta.name, meta.desc),
            // The client may have lost a conversation's metadata across a restart;
            // the stored row keeps what the interface last knew about it.
            Err(_) => store
                .title_and_description(convo_id)
                .ok()
                .flatten()
                .unwrap_or_default(),
        }
    } else {
        (String::new(), String::new())
    };
    let convo = Conversation {
        convo_id: convo_id.to_string(),
        class,
        protocol,
        title,
        description,
        members,
    };
    if let Err(e) = store.save_conversation(&convo) {
        tracing::warn!(error = %e, "logos: cannot store the conversation");
    }
    convo
}

fn channel_from_conversation(client: &LogosChatClient, convo: &Conversation) -> Channel {
    let can_send = client.can_send(&convo.convo_id);
    let can_receive = client.can_receive(&convo.convo_id);
    Channel {
        id: convo.convo_id.clone(),
        backend: ChatBackend::Logos,
        kind: if convo.class == "direct" {
            ChannelKind::Direct
        } else {
            ChannelKind::Group
        },
        title: convo.title.clone(),
        description: convo.description.clone(),
        members: convo.members.clone(),
        live: can_send || can_receive,
        // A conversation of a previous session that cannot be posted to is shown
        // for its history only.
        history_only: !can_send,
        active: true,
        muted: false,
        unread_count: 0,
        community_id: None,
    }
}

fn message_from_stored(stored: &StoredMessage) -> Message {
    let message = &stored.message;
    Message {
        id: message.message_id.clone().unwrap_or_default(),
        channel_id: message.convo_id.clone(),
        sender: message.sender_account.clone().unwrap_or_default(),
        content: String::from_utf8_lossy(&message.content).into_owned(),
        timestamp_ms: message.timestamp_ms.max(0) as u64,
        delivered: stored.delivered,
        from_self: message.direction == Direction::Sent,
        // libchat has no edit operation.
        edited: false,
    }
}

fn drop_open(open: Open) {
    let Open {
        client,
        events,
        previous_cwd,
        ..
    } = open;
    // Dropping the client stops the delivery node and closes the event stream;
    // the events thread then exits on the closed channel.
    drop(client);
    if let Some(handle) = events {
        let _ = handle.join();
    }
    if let Err(e) = std::env::set_current_dir(&previous_cwd) {
        tracing::warn!(error = %e, dir = %previous_cwd.display(), "logos: cannot restore the working directory");
    }
}

fn take_open() {
    let taken = state().take();
    if let Some(open) = taken {
        drop_open(open);
    }
}

/// Seed of the Logos account key, derived from the profile's seed phrase.
///
/// The account is the Logos identity of the profile: its address is the same on
/// every device the profile is opened on, unlike the per-installation signing
/// key that stays in each device's `chat.db`. The phrase is the same root the
/// Status key comes from, with a domain of its own so the two keys cannot be
/// confused.
pub fn derive_account_seed(words: &[String]) -> Zeroizing<[u8; DB_KEY_LEN]> {
    let mut hasher = Sha256::new();
    hasher.update(b"stauri-logos-account-v1|");
    hasher.update(words.join(" ").as_bytes());
    let digest = hasher.finalize();
    let mut seed = Zeroizing::new([0u8; DB_KEY_LEN]);
    seed.copy_from_slice(&digest);
    seed
}

/// Ensures `chat.db` holds an installation endorsed by the profile's Logos
/// account (`account_key`, address `account_addr`), creating and endorsing a
/// fresh one when the store has none.
///
/// An installation left from the old per-device random account is dropped: its
/// MLS state belongs to an identity nobody can reach any more. The endorsement
/// is published to the account log before the installation is stored, so a
/// failed publish leaves nothing behind and the next open tries again.
///
/// # Errors
/// `Backend` when the account log cannot be published or the store cannot be
/// written; `Io` when the old `chat.db` cannot be removed.
fn ensure_profile_installation(
    db_path: &str,
    db_key: &DbKey,
    account_key: &Ed25519SigningKey,
    account_addr: &AccountAddr,
) -> AppResult<()> {
    let open_store = || {
        SqliteStore::new(StorageConfig::EncryptedWithKey {
            path: db_path.to_string(),
            key: db_key.clone(),
        })
        .map_err(|e| AppError::backend(format!("logos chat.db: {e}")))
    };
    let mut store = open_store()?;
    if let Some(installation) = Installation::load(&store)
        .map_err(|e| AppError::backend(format!("logos installation: {e}")))?
    {
        if installation.account() == account_addr {
            return Ok(());
        }
        // The old per-device identity: a new account address cannot take over
        // its store, so the database starts over (app.db with the history stays).
        drop(store);
        for suffix in ["", "-wal", "-shm"] {
            let path = format!("{db_path}{suffix}");
            if let Err(e) = std::fs::remove_file(&path)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Err(AppError::io(format!("{path}: {e}")));
            }
        }
        tracing::info!("logos: old per-device identity replaced by the profile account");
        store = open_store()?;
    }

    let pending = PendingInstallation::generate();
    let signer = logos_account_log::Ed25519VerifyingKey::from_canonical_slice(
        &pending.endorsement_request(),
    )
    .map_err(|e| AppError::internal(format!("logos installation key: {e}")))?;
    // Another device may have appended to the same account log: re-read and
    // retry when the publish loses that race.
    let mut last_error = String::new();
    let mut published = false;
    for attempt in 0..3 {
        let mut account =
            Account::from_signing_key(account_key.clone(), HttpAuthClient::new(REGISTRY_ENDPOINT));
        match account.update().endorse_chat_signer(&signer).publish() {
            Ok(_) => {
                published = true;
                break;
            }
            Err(e) => {
                last_error = e.to_string();
                // Already endorsed: a retry after a publish whose answer was lost.
                let auth = HttpAuthClient::new(REGISTRY_ENDPOINT);
                if let Ok(Some(log)) = auth.fetch(account_addr)
                    && let Ok(log) = log.verify(account_addr)
                    && log.chat_signers().contains(&signer)
                {
                    published = true;
                    break;
                }
                tracing::warn!(attempt, error = %last_error, "logos: account log publish failed");
                std::thread::sleep(std::time::Duration::from_millis(500 * (attempt + 1)));
            }
        }
    }
    if !published {
        return Err(AppError::backend(format!(
            "logos: cannot endorse the installation in the account log: {last_error}"
        )));
    }
    let installation = pending.complete(account_addr.clone());
    installation
        .save(&mut store)
        .map_err(|e| AppError::backend(format!("logos installation save: {e}")))?;
    Ok(())
}

/// Opens the Logos client of the signed-in profile.
///
/// Idempotent for the same profile. An open client of another profile is closed
/// first. The embedded node writes `data/messaging.db` relative to the process
/// working directory, so the directory is switched to the profile directory
/// while the client is open and restored by [`close_blocking`].
///
/// `account_seed` is the 32-byte seed of the profile's Logos account key (see
/// [`derive_account_seed`]): every device of the profile opens with the same
/// account address, each with an installation of its own.
///
/// # Errors
/// `Config` when no profile is signed in or the password is empty; `Io` when the
/// directories cannot be created or the working directory cannot be changed;
/// `Backend` when logos-chat cannot open the database or start the node.
pub fn open_blocking(
    password: String,
    account_seed: Zeroizing<[u8; DB_KEY_LEN]>,
) -> AppResult<LogosInfo> {
    if password.is_empty() {
        return Err(AppError::config("password is required"));
    }
    let session =
        crate::session::current().ok_or_else(|| AppError::config("logos: no signed-in profile"))?;
    let guard = state();
    if let Some(existing) = guard.as_ref()
        && existing.profile == session
    {
        return Ok(existing.info.clone());
    }
    drop(guard);
    take_open();
    let mut guard = state();

    let base = crate::appdirs::data_dir()
        .ok_or_else(|| AppError::config("no application data directory"))?;
    let profile_dir = base
        .join("logos")
        .join(&session.network)
        .join(&session.key_uid);
    std::fs::create_dir_all(&profile_dir)
        .map_err(|e| AppError::io(format!("{}: {e}", profile_dir.display())))?;

    let key = derive_db_key(&password, &session.network, &session.key_uid)?;
    let db_path = profile_dir.join("chat.db").to_string_lossy().into_owned();
    let preset = std::env::var("STAURI_LOGOS_PRESET").unwrap_or_else(|_| "logos.test".to_string());
    let log_level = std::env::var("STAURI_LOGOS_LOG_LEVEL").unwrap_or_else(|_| "ERROR".to_string());
    let previous_cwd =
        std::env::current_dir().map_err(|e| AppError::io(format!("working directory: {e}")))?;
    std::env::set_current_dir(&profile_dir)
        .map_err(|e| AppError::io(format!("{}: {e}", profile_dir.display())))?;

    let p2p = P2pConfig {
        preset: preset.clone(),
        log_level,
        ..Default::default()
    };
    let db_key = DbKey::from_encryption_key(*key);
    let account_key = Ed25519SigningKey::from_seed(&account_seed);
    let account_addr = AccountAddr::from(&account_key.verifying_key());
    if let Err(e) = ensure_profile_installation(&db_path, &db_key, &account_key, &account_addr) {
        let _ = std::env::set_current_dir(&previous_cwd);
        return Err(e);
    }
    let mut config = LogosConfig::new(db_path, db_key);
    config.set_p2p_config(p2p);
    let (client, events) = match open(config) {
        Ok(pair) => pair,
        Err(e) => {
            let _ = std::env::set_current_dir(&previous_cwd);
            return Err(AppError::backend(format!("logos chat: {e}")));
        }
    };
    let info = LogosInfo {
        address: client.addr().to_string(),
        installation: client.installation_name(),
        preset,
        profile_dir: profile_dir.to_string_lossy().into_owned(),
    };
    let store = match AppStore::open(&profile_dir.join("app.db")) {
        Ok(store) => Arc::new(Mutex::new(store)),
        Err(e) => {
            drop(client);
            let _ = std::env::set_current_dir(&previous_cwd);
            return Err(AppError::io(format!("logos app.db: {e}")));
        }
    };
    let classes: Arc<Mutex<HashMap<String, String>>> = Arc::new(Mutex::new(HashMap::new()));
    let store_events = store.clone();
    let classes_events = classes.clone();
    let events_thread = std::thread::Builder::new()
        .name("logos-chat-events".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                match event {
                    Event::ConversationStarted { convo_id, class } => {
                        let class = match class {
                            ConversationClass::Dm => "direct",
                            ConversationClass::Group => "group",
                        };
                        if let Ok(mut map) = classes_events.lock() {
                            map.insert(convo_id.to_string(), class.to_string());
                        }
                        emit_changed("started", &convo_id);
                    }
                    Event::MessageReceived {
                        convo_id,
                        content,
                        sender,
                        message_id,
                        ..
                    } => {
                        let message = StoredMsg {
                            chat_id: convo_id.to_string(),
                            convo_id: convo_id.to_string(),
                            direction: Direction::Received,
                            sender_account: Some(sender.account().to_string()),
                            sender_installation: Some(sender.signer().to_string()),
                            message_id: Some(message_id),
                            timestamp_ms: now_ms(),
                            content,
                        };
                        if let Ok(store) = store_events.lock()
                            && let Err(e) = store.record_message(&message)
                        {
                            tracing::warn!(error = %e, "logos: cannot store a received message");
                        }
                        emit_changed("received", &convo_id);
                    }
                    Event::MessageDelivered {
                        convo_id,
                        message_id,
                    } => {
                        if let Ok(store) = store_events.lock() {
                            let _ = store.mark_delivered(&convo_id, &message_id);
                        }
                        emit_changed("delivered", &convo_id);
                    }
                    Event::ConversationMembersChanged { convo_id } => {
                        emit_changed("members", &convo_id);
                    }
                    Event::GroupSyncChanged { convo_id, .. } => {
                        emit_changed("sync", &convo_id);
                    }
                    _ => {}
                }
            }
        })
        .map_err(|e| {
            let _ = std::env::set_current_dir(&previous_cwd);
            AppError::internal(format!("logos events thread: {e}"))
        })?;

    *guard = Some(Open {
        client: Mutex::new(client),
        store,
        classes,
        events: Some(events_thread),
        info: info.clone(),
        profile: session,
        previous_cwd,
    });
    tracing::info!(address = %info.address, preset = %info.preset, "logos chat opened");
    Ok(info)
}

/// Closes the Logos client of the signed-in profile, if open.
pub fn close_blocking() {
    take_open();
}

/// Info of the open client, if any.
pub fn status() -> Option<LogosInfo> {
    state().as_ref().map(|open| open.info.clone())
}

/// Conversations of the open client, refreshed into `app.db` and mapped into the
/// domain model. Empty when the client is closed.
pub fn list_channels_blocking() -> AppResult<Vec<Channel>> {
    let guard = state();
    let Some(open) = guard.as_ref() else {
        return Ok(Vec::new());
    };
    let client = open
        .client
        .lock()
        .map_err(|_| AppError::internal("logos client lock poisoned"))?;
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    let ids = client
        .list_all_conversations()
        .map_err(|e| AppError::backend(format!("logos conversations: {e}")))?;
    let mut out = Vec::new();
    for id in ids {
        let convo = refresh_conversation(&client, &store, &open.classes, &id, None);
        out.push(channel_from_conversation(&client, &convo));
    }
    Ok(out)
}

/// Whether `channel_id` is a conversation of the open Logos client.
pub fn owns_channel_blocking(channel_id: &str) -> bool {
    let guard = state();
    let Some(open) = guard.as_ref() else {
        return false;
    };
    if let Ok(store) = open.store.lock()
        && store.class_of(channel_id).ok().flatten().is_some()
    {
        return true;
    }
    open.client
        .lock()
        .ok()
        .and_then(|client| client.list_all_conversations().ok())
        .is_some_and(|ids| ids.iter().any(|id| id == channel_id))
}

/// The newest `limit` stored messages of a Logos channel, newest first.
///
/// # Errors
/// `Internal` when a lock is poisoned; the store reads never fail on an unknown
/// conversation (it has no messages then).
pub fn messages_blocking(channel_id: &str, limit: usize) -> AppResult<MessagesPage> {
    let guard = state();
    let Some(open) = guard.as_ref() else {
        return Err(AppError::config("logos: the client is not open"));
    };
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    let mut stored = store
        .messages(channel_id, limit.clamp(1, 500))
        .map_err(|e| AppError::io(format!("logos app.db: {e}")))?;
    stored.reverse(); // newest first, like wakuext_chatMessages
    Ok(MessagesPage {
        messages: stored.iter().map(message_from_stored).collect(),
        // History paging of the app store is a later step; an empty cursor ends it.
        cursor: String::new(),
    })
}

/// Every stored message of a Logos channel, oldest first (from `app.db`).
///
/// # Errors
/// `Config` when the client is closed; `Io` when `app.db` cannot be read.
pub fn all_messages_blocking(channel_id: &str) -> AppResult<Vec<Message>> {
    let guard = state();
    let Some(open) = guard.as_ref() else {
        return Err(AppError::config("logos: the client is not open"));
    };
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    let stored = store
        .all_messages(channel_id)
        .map_err(|e| AppError::io(format!("logos app.db: {e}")))?;
    Ok(stored.iter().map(message_from_stored).collect())
}

/// Conversations `app.db` knows with exactly this description, newest
/// activity first. Empty when the client is closed.
///
/// # Errors
/// `Internal` when a lock is poisoned; `Io` when `app.db` cannot be read.
pub fn stored_conversations_blocking(description: &str) -> AppResult<Vec<Conversation>> {
    let guard = state();
    let Some(open) = guard.as_ref() else {
        return Ok(Vec::new());
    };
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    store
        .conversations_by_description(description)
        .map_err(|e| AppError::io(format!("logos app.db: {e}")))
}

/// Description of a Logos group: from the client while it knows the
/// conversation, from `app.db` otherwise.
///
/// # Errors
/// `Internal` when a lock is poisoned; `Io` when `app.db` cannot be read.
pub fn group_description_blocking(channel_id: &str) -> AppResult<Option<String>> {
    let guard = state();
    let Some(open) = guard.as_ref() else {
        return Ok(None);
    };
    if let Ok(client) = open.client.lock()
        && let Ok(meta) = client.group_metadata(channel_id)
        && !meta.desc.is_empty()
    {
        return Ok(Some(meta.desc));
    }
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    store
        .description_of(channel_id)
        .map_err(|e| AppError::io(format!("logos app.db: {e}")))
}

fn require_open(guard: &Option<Open>) -> AppResult<&Open> {
    guard
        .as_ref()
        .ok_or_else(|| AppError::config("logos: the client is not open"))
}

/// Sends `text` to a Logos channel, stores it as sent and returns the message id.
///
/// # Errors
/// `Config` for an empty or overlong text or a closed client; `Backend` when
/// logos-chat refuses to send.
pub fn send_message_blocking(channel_id: String, text: String) -> AppResult<String> {
    if text.trim().is_empty() {
        return Err(AppError::config("message text is required"));
    }
    if text.chars().count() > MAX_MESSAGE_CHARS {
        return Err(AppError::config("message text is too long"));
    }
    let guard = state();
    let open = require_open(&guard)?;
    let installation = open.info.installation.clone();
    let address = open.info.address.clone();
    let mut client = open
        .client
        .lock()
        .map_err(|_| AppError::internal("logos client lock poisoned"))?;
    let id = client
        .send_message(&channel_id, text.as_bytes())
        .map_err(|e| AppError::backend(format!("logos send: {e}")))?;
    drop(client);
    let message = StoredMsg {
        chat_id: channel_id.clone(),
        convo_id: channel_id.clone(),
        direction: Direction::Sent,
        sender_account: Some(address),
        sender_installation: Some(installation),
        message_id: Some(id.clone()),
        timestamp_ms: now_ms(),
        content: text.into_bytes(),
    };
    if let Ok(store) = open.store.lock()
        && let Err(e) = store.record_message(&message)
    {
        tracing::warn!(error = %e, "logos: cannot store a sent message");
    }
    emit_changed("sent", &channel_id);
    Ok(id)
}

/// Creates a direct conversation with `peer` (a Logos address) and returns it
/// as a channel.
///
/// # Errors
/// `Config` for a closed client; `Backend` when logos-chat refuses the address
/// or the creation.
pub fn create_direct_blocking(peer: String) -> AppResult<Channel> {
    let guard = state();
    let open = require_open(&guard)?;
    let mut client = open
        .client
        .lock()
        .map_err(|_| AppError::internal("logos client lock poisoned"))?;
    let id = client
        .create_direct_conversation(&peer)
        .map_err(|e| AppError::backend(format!("logos direct: {e}")))?;
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    let convo = refresh_conversation(&client, &store, &open.classes, &id, Some("direct"));
    let channel = channel_from_conversation(&client, &convo);
    drop(store);
    drop(client);
    emit_changed("created", &id);
    Ok(channel)
}

/// Creates a group (a channel) with `name` and `description` whose participants
/// are every installation of the given accounts, and returns it as a channel.
/// An empty list creates a group with only this installation.
///
/// # Errors
/// `Config` for an empty name or a closed client; `Backend` when logos-chat
/// refuses the creation or cannot resolve an account.
pub fn create_group_for_accounts_blocking(
    name: String,
    description: String,
    accounts: Vec<String>,
) -> AppResult<Channel> {
    if name.trim().is_empty() {
        return Err(AppError::config("name is required"));
    }
    let guard = state();
    let open = require_open(&guard)?;
    let mut client = open
        .client
        .lock()
        .map_err(|_| AppError::internal("logos client lock poisoned"))?;
    let refs: Vec<&str> = accounts.iter().map(String::as_str).collect();
    let id = client
        .create_group_conversation(&refs, GroupMetadata::new(name, description))
        .map_err(|e| AppError::backend(format!("logos group: {e}")))?;
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    let convo = refresh_conversation(&client, &store, &open.classes, &id, Some("group"));
    let channel = channel_from_conversation(&client, &convo);
    drop(store);
    drop(client);
    emit_changed("created", &id);
    Ok(channel)
}

/// Adds every installation of `accounts` that is not a member of the group yet.
/// Returns whether a member was added.
///
/// # Errors
/// `Config` for a closed client; `Backend` when logos-chat refuses the add.
pub fn add_accounts_to_group_blocking(
    channel_id: String,
    accounts: Vec<String>,
) -> AppResult<bool> {
    let guard = state();
    let open = require_open(&guard)?;
    let mut client = open
        .client
        .lock()
        .map_err(|_| AppError::internal("logos client lock poisoned"))?;
    let wanted = client
        .participants(&channel_id)
        .map_err(|e| AppError::backend(format!("logos participants: {e}")))?;
    let pending: Vec<String> = accounts
        .into_iter()
        .filter(|account| {
            account
                .parse::<logos_account::AccountAddr>()
                .is_ok_and(|addr| !wanted.contains(&addr))
        })
        .collect();
    if pending.is_empty() {
        return Ok(false);
    }
    let refs: Vec<&str> = pending.iter().map(String::as_str).collect();
    client
        .add_group_participants(&channel_id, &refs)
        .map_err(|e| AppError::backend(format!("logos add members: {e}")))?;
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    let _ = refresh_conversation(&client, &store, &open.classes, &channel_id, None);
    Ok(true)
}

/// Creates a group (a channel) with `name` and `description`, only this
/// installation as a member, and returns it as a channel.
///
/// # Errors
/// `Config` for an empty name or a closed client; `Backend` when logos-chat
/// refuses the creation.
pub fn create_group_blocking(name: String, description: String) -> AppResult<Channel> {
    if name.trim().is_empty() {
        return Err(AppError::config("name is required"));
    }
    let guard = state();
    let open = require_open(&guard)?;
    let mut client = open
        .client
        .lock()
        .map_err(|_| AppError::internal("logos client lock poisoned"))?;
    let id = client
        .create_group_conversation(&[], GroupMetadata::new(name, description))
        .map_err(|e| AppError::backend(format!("logos group: {e}")))?;
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    let convo = refresh_conversation(&client, &store, &open.classes, &id, Some("group"));
    let channel = channel_from_conversation(&client, &convo);
    drop(store);
    drop(client);
    emit_changed("created", &id);
    Ok(channel)
}

/// Adds `members` (Logos addresses) to a group. The add lands asynchronously
/// in logos-chat; the roster changes with the member change event.
///
/// # Errors
/// `Config` for an empty list or a closed client; `Backend` when logos-chat
/// refuses the add.
pub fn add_members_blocking(channel_id: String, members: Vec<String>) -> AppResult<()> {
    let members: Vec<String> = members
        .into_iter()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if members.is_empty() {
        return Err(AppError::config("members are required"));
    }
    let guard = state();
    let open = require_open(&guard)?;
    let mut client = open
        .client
        .lock()
        .map_err(|_| AppError::internal("logos client lock poisoned"))?;
    let refs: Vec<&str> = members.iter().map(String::as_str).collect();
    client
        .add_group_participants(&channel_id, &refs)
        .map_err(|e| AppError::backend(format!("logos add members: {e}")))?;
    let store = open
        .store
        .lock()
        .map_err(|_| AppError::internal("logos store lock poisoned"))?;
    let _ = refresh_conversation(&client, &store, &open.classes, &channel_id, None);
    drop(store);
    drop(client);
    emit_changed("members", &channel_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_db_key_is_deterministic_and_bound_to_password_profile_and_network() {
        let a = derive_db_key("Passw0rd!", "mainnet", "0xkey1").unwrap();
        let b = derive_db_key("Passw0rd!", "mainnet", "0xkey1").unwrap();
        assert_eq!(*a, *b, "the same inputs give the same key");
        assert_eq!(a.len(), 32);
        let other_password = derive_db_key("Passw0rd?", "mainnet", "0xkey1").unwrap();
        let other_key = derive_db_key("Passw0rd!", "mainnet", "0xkey2").unwrap();
        let other_network = derive_db_key("Passw0rd!", "sepolia", "0xkey1").unwrap();
        assert_ne!(*a, *other_password);
        assert_ne!(*a, *other_key);
        assert_ne!(*a, *other_network);
        assert_eq!(
            db_key_salt("mainnet", "0xkey1"),
            db_key_salt("mainnet", "0xkey1")
        );
        assert_ne!(
            db_key_salt("mainnet", "0xkey1"),
            db_key_salt("sepolia", "0xkey1")
        );
    }

    #[test]
    fn the_account_seed_is_derived_from_the_words_and_nothing_else() {
        let words: Vec<String> = "one two three".split(' ').map(str::to_owned).collect();
        let a = derive_account_seed(&words);
        let b = derive_account_seed(&words);
        assert_eq!(
            *a, *b,
            "the same phrase gives the same Logos account on every device"
        );
        assert_eq!(a.len(), DB_KEY_LEN);
        let other = derive_account_seed(&["one".to_owned(), "two".to_owned(), "four".to_owned()]);
        assert_ne!(*a, *other);
        // The domain separates the Logos account key from the Status key derived
        // from the same phrase.
        let status_like = Sha256::digest(b"one two three");
        assert_ne!(&a[..], &status_like[..]);
    }

    #[test]
    fn the_class_comes_from_the_protocol_and_metadata() {
        // A direct chat is DirectV1 for the initiator and GroupV1 for the peer:
        // the peer's side has no group metadata.
        assert_eq!(class_from_protocol(Some("DirectV1"), false), "direct");
        assert_eq!(class_from_protocol(Some("GroupV1"), false), "direct");
        assert_eq!(class_from_protocol(Some("GroupV1"), true), "group");
        assert_eq!(class_from_protocol(Some("GroupV3"), true), "group");
        assert_eq!(class_from_protocol(Some("GroupV3"), false), "group");
        assert_eq!(class_from_protocol(Some("Future"), true), "group");
        assert_eq!(class_from_protocol(Some("Future"), false), "direct");
        assert_eq!(class_from_protocol(None, false), "direct");
    }

    #[test]
    fn a_stored_message_maps_into_the_domain_model() {
        let stored = StoredMessage {
            seq: 1,
            message: StoredMsg {
                chat_id: "c1".into(),
                convo_id: "c1".into(),
                direction: Direction::Sent,
                sender_account: Some("0xme".into()),
                sender_installation: Some("inst".into()),
                message_id: Some("m1".into()),
                timestamp_ms: 1_700_000_000_000,
                content: b"hello".to_vec(),
            },
            delivered: true,
        };
        let message = message_from_stored(&stored);
        assert_eq!(message.id, "m1");
        assert_eq!(message.channel_id, "c1");
        assert_eq!(message.sender, "0xme");
        assert_eq!(message.content, "hello");
        assert_eq!(message.timestamp_ms, 1_700_000_000_000);
        assert!(message.delivered);
        assert!(message.from_self);

        let mut received = stored.clone();
        received.message.direction = Direction::Received;
        received.delivered = false;
        let message = message_from_stored(&received);
        assert!(!message.from_self);
        assert!(!message.delivered);
    }

    #[test]
    fn commands_need_an_open_client() {
        // No client is opened in unit tests: the commands report that clearly.
        assert!(status().is_none());
        assert!(list_channels_blocking().unwrap().is_empty());
        assert!(!owns_channel_blocking("c1"));
        assert!(messages_blocking("c1", 20).is_err());
        assert!(send_message_blocking("c1".into(), "hi".into()).is_err());
        assert!(create_direct_blocking("peer".into()).is_err());
        assert!(create_group_blocking("name".into(), "desc".into()).is_err());
        assert!(add_members_blocking("c1".into(), vec!["peer".into()]).is_err());
    }
}
