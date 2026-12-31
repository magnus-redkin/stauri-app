//! Notes as a core module: the log transport, the commands and live updates.
//!
//! Notes are a permanent part of Stauri alongside Messaging and Wallet, not a
//! plugin. The record format and the local log live in [`crate::notes`]; this
//! module moves them between devices and keeps the local view current:
//!
//! 1. a personal chat whose topic is derived from the profile key — every device
//!    computes the same id, so nothing is exchanged;
//! 2. a pointer message `notes-community:0x…` in that chat, published once by the
//!    first device, read by the rest from the chat history;
//! 3. the notes records themselves as JSON messages in the community's `general`
//!    channel, which status-go encrypts and the store nodes keep for a late
//!    device.
//!
//! There is no synchronisation procedure for the user: opening the section asks
//! [`notes_refresh`], which sends the outbox, requests the mailserver history and
//! reads every page of both chats; a `messages.new` signal for either chat
//! schedules another pull ([`start_watcher`]). The merge rule lives in
//! [`crate::notes`], so a re-delivery of the same record — a crash between send
//! and settle, a retry after a failed send — changes nothing.
//!
//! The Logos transport ([`crate::notes_logos`]) carries the same records in a
//! Logos group named "Notes". During the transition both transports are read on
//! every pull; writes go to Logos when its client is open and to Status
//! otherwise, and a Logos send the client refuses falls back to Status.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::core::error::{AppError, AppResult};
use crate::notes::{Note, NoteRecord, Store};
use serde_json::{Value, json};

/// One flush at a time: two concurrent attempts would send the same queued
/// records twice.
static FLUSH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Prefix of the pointer message that carries the community id.
const POINTER_PREFIX: &str = "notes-community:";
/// How many records to read from the channel in one page.
const PAGE: u32 = 200;
/// Upper bound of pages read for one chat. 100 pages of 200 messages is far
/// beyond a realistic notes log and stops a broken cursor answer from looping.
const MAX_PAGES: usize = 100;
/// Event emitted to the interface when the notes changed (a write or a pull).
const EVENT_CHANGED: &str = "notes-changed";
/// Debounce after a live signal, so a burst of messages costs one pull.
const LIVE_REFRESH_DELAY: Duration = Duration::from_millis(500);

/// What one pull did.
#[derive(Debug, Default, serde::Serialize)]
pub struct SyncReport {
    /// Records that were new to the local log.
    pub added: usize,
    /// The community the notes live in, once known.
    pub community: String,
}

/// The personal topic for a profile key.
///
/// # Remarks
/// The same derivation the spike uses (sha256 of the key) so a device built with
/// either version finds the same chat. The key is public, so the topic is not a
/// secret: what protects the notes is the community channel's encryption.
pub fn topic_for(public_key: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(public_key.as_bytes());
    format!(
        "0x{}",
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}

/// The community id carried by a pointer message.
pub fn pointer_of(text: &str) -> Option<String> {
    let rest = text.trim().strip_prefix(POINTER_PREFIX)?;
    let id = rest.split_whitespace().next().unwrap_or_default();
    let ok = id.starts_with("0x") && id.len() > 2 && id[2..].chars().all(|c| c.is_ascii_hexdigit());
    ok.then(|| id.to_string())
}

/// The first pointer among a chat's messages.
pub fn pointer_in(messages: &[Value]) -> Option<String> {
    messages
        .iter()
        .filter_map(|m| m.get("text").and_then(|t| t.as_str()))
        .find_map(pointer_of)
}

/// Where the notes travel: the two chats the chat list must not show.
#[derive(Debug, Default, serde::Serialize, PartialEq)]
pub struct Transport {
    /// The personal chat that carries the pointer.
    pub topic: String,
    /// The community whose channel carries the records; absent until known.
    pub community: Option<String>,
}

/// Parses the notes records out of a chat's messages.
///
/// # Remarks
/// Every other message is ignored: the personal chat also carries the pointer,
/// and a channel may one day carry things this build does not know.
pub fn records_in(messages: &[Value]) -> Vec<NoteRecord> {
    messages
        .iter()
        .filter_map(|m| m.get("text").and_then(|t| t.as_str()))
        .filter_map(|text| crate::notes::parse_record(text).ok())
        .collect()
}

async fn rpc(method: &str, params: Value) -> AppResult<Value> {
    crate::core::inprocess::call_rpc(method, params).await
}

/// Reads every message of a chat.
///
/// `wakuext_chatMessages` returns the newest page first and a cursor for the
/// next, older one. The loop follows the cursor until the history ends; a
/// repeated or missing cursor and an empty page stop it, so an unexpected
/// answer cannot spin forever.
async fn chat_messages(chat_id: &str) -> AppResult<Vec<Value>> {
    let mut all: Vec<Value> = Vec::new();
    let mut cursor = String::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for page in 0..MAX_PAGES {
        let res = rpc("wakuext_chatMessages", json!([chat_id, cursor, PAGE])).await?;
        let messages: Vec<Value> = res
            .get("messages")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default();
        let empty = messages.is_empty();
        all.extend(messages);
        let next = res
            .get("cursor")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();
        if next.is_empty() || empty || !seen.insert(next.clone()) {
            return Ok(all);
        }
        cursor = next;
        if page + 1 == MAX_PAGES {
            tracing::warn!(chat = %chat_id, "notes: history paging stopped at the page limit");
        }
    }
    Ok(all)
}

/// Asks the mailserver for older messages. Does not wait for the answer.
///
/// @remarks
/// The request itself is a network round trip, and its completion only means the
/// request was sent: messages arrive later, as signals, and the watcher pulls
/// again when they do. The pull reads the local history at once; what the
/// request brings shows up shortly after, without the user doing anything.
fn fetch_history(chat_id: &str) {
    let chat = chat_id.to_string();
    tokio::spawn(async move {
        if let Err(e) = rpc("wakuext_fetchMessages", json!([{ "id": chat }])).await {
            tracing::warn!(chat = %chat, error = %e.message, "notes: history request failed");
        }
    });
}

/// Community and its channel, resolved once per profile.
///
/// @remarks
/// Resolving goes to the network (`wakuext_fetchCommunity` with
/// `waitForResponse`), so doing it on every open held the plugin for seconds for
/// an answer that cannot change while the profile stays signed in. The pair is
/// remembered and reused; a failed resolution is not cached.
static RESOLVED: std::sync::Mutex<Option<(String, String, String)>> = std::sync::Mutex::new(None);

/// Chats of the signed-in profile that the signal watcher follows.
static WATCHED: std::sync::Mutex<Option<(String, Vec<String>)>> = std::sync::Mutex::new(None);

fn watch_chat(key: &str, chat: &str) {
    if chat.is_empty() {
        return;
    }
    if let Ok(mut guard) = WATCHED.lock() {
        match guard.as_mut() {
            Some((cached_key, chats)) if cached_key == key => {
                if !chats.iter().any(|c| c == chat) {
                    chats.push(chat.to_string());
                }
            }
            _ => *guard = Some((key.to_string(), vec![chat.to_string()])),
        }
    }
}

fn is_watched(chat: &str) -> bool {
    WATCHED.lock().ok().is_some_and(|guard| {
        guard
            .as_ref()
            .is_some_and(|(_, chats)| chats.iter().any(|c| c == chat))
    })
}

async fn resolved_transport(key: &str, topic: &str) -> AppResult<(String, String)> {
    if let Some((cached_key, community, chat)) = RESOLVED.lock().ok().and_then(|g| g.clone())
        && cached_key == key
    {
        watch_chat(key, topic);
        watch_chat(key, &chat);
        return Ok((community, chat));
    }
    let community = ensure_community(topic).await?;
    let chat = channel_id(&community).await?;
    if let Ok(mut guard) = RESOLVED.lock() {
        *guard = Some((key.to_string(), community.clone(), chat.clone()));
    }
    watch_chat(key, topic);
    watch_chat(key, &chat);
    Ok((community, chat))
}

async fn public_key() -> AppResult<String> {
    let settings = rpc("settings_getSettings", json!([])).await?;
    settings
        .get("public-key")
        .and_then(|k| k.as_str())
        .map(str::to_string)
        .ok_or_else(|| AppError::config("notes: the profile has no public key"))
}

/// Finds the community id in the personal chat, creating the community when the
/// chat has no pointer yet.
async fn ensure_community(topic: &str) -> AppResult<String> {
    rpc("wakuext_createPublicChat", json!([{ "id": topic }])).await?;
    fetch_history(topic);
    let messages = chat_messages(topic).await?;
    if let Some(id) = pointer_in(&messages) {
        return Ok(id);
    }

    let created = rpc(
        "wakuext_createCommunity",
        json!([{
            "name": "Notes",
            "description": "Personal notes log",
            "color": "#4360DF",
            "emoji": "",
            "membership": 1,
            "ensOnly": false,
            "image": "",
            "imageAx": 0, "imageAy": 0, "imageBx": 0, "imageBy": 0,
            "banner": { "imagePath": "", "x": 0, "y": 0, "width": 0, "height": 0 },
        }]),
    )
    .await?;
    let id = created
        .get("communities")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("id"))
        .and_then(|id| id.as_str())
        .ok_or_else(|| AppError::internal("notes: community was not created"))?
        .to_string();
    rpc(
        "wakuext_sendChatMessage",
        json!([{
            "id": "",
            "chatId": topic,
            "text": format!("{POINTER_PREFIX}{id}"),
            "contentType": 1,
            "communityId": "",
            "responseTo": "",
        }]),
    )
    .await?;
    tracing::info!(community = %id, "notes: community created");
    Ok(id)
}

/// The community's `general` channel: `<community id><channel uuid>`.
async fn channel_id(community_id: &str) -> AppResult<String> {
    let community = rpc(
        "wakuext_fetchCommunity",
        json!([{ "communityKey": community_id, "tryDatabase": true, "waitForResponse": true }]),
    )
    .await?;
    let chat = community
        .get("chats")
        .and_then(|c| c.as_object())
        .and_then(|chats| chats.values().next())
        .and_then(|chat| chat.get("id"))
        .and_then(|id| id.as_str())
        .ok_or_else(|| AppError::internal("notes: the community has no channel"))?;
    Ok(format!("{community_id}{chat}"))
}

/// Appends one record to the notes channel.
async fn send_record(chat: &str, community: &str, record: &NoteRecord) -> AppResult<()> {
    let text = serde_json::to_string(record)
        .map_err(|e| AppError::internal(format!("notes: record: {e}")))?;
    rpc(
        "wakuext_sendChatMessage",
        json!([{
            "id": "",
            "chatId": chat,
            "text": text,
            "contentType": 1,
            "communityId": community,
            "responseTo": "",
        }]),
    )
    .await?;
    Ok(())
}

/// Sends the outbox, oldest first.
///
/// Returns how many records the channel accepted. A failed record and everything
/// queued after it stay in the outbox for the next attempt; the ones already
/// accepted are settled even when the chain breaks midway.
///
/// # Errors
/// `Backend` when the messenger is not running; `Io` when the outbox cannot be
/// read or written; `Internal` when the chain cannot be resolved.
///
/// # Remarks
/// At-least-once: a record sent just before a crash is sent again next time, and
/// the merge rule makes the repeat harmless.
pub(crate) async fn flush_store(store: &Store) -> AppResult<usize> {
    let _guard = FLUSH.lock().await;
    let pending = store.pending()?;
    if pending.is_empty() {
        return Ok(0);
    }
    let epoch = crate::session::epoch();

    // The active transport is Logos while its client is open. A refusal there
    // (a group the client lost after a restart, a node that is not ready) sends
    // the rest through Status so a note still travels.
    if crate::notes_logos::available() {
        let records = pending.clone();
        let (sent, failure) = tokio::task::spawn_blocking(move || {
            crate::notes_logos::send_records_blocking(&records)
        })
        .await
        .map_err(|e| AppError::internal(format!("notes: logos flush panicked: {e}")))?;
        let count = sent.len();
        if count > 0 {
            store.settle(&sent)?;
        }
        if failure.is_none() {
            tracing::info!(sent = count, transport = "logos", "notes: flushed");
            return Ok(count);
        }
        let error = failure.unwrap_or_else(|| AppError::internal("notes: logos flush failed"));
        tracing::warn!(error = %error.message, sent = count, "notes: logos flush failed, trying Status");
        let rest: Vec<NoteRecord> = pending
            .into_iter()
            .filter(|r| !sent.iter().any(|s| same_record(s, r)))
            .collect();
        if rest.is_empty() {
            return Err(error);
        }
        return Ok(count + flush_status(store, &rest, epoch).await?);
    }

    flush_status(store, &pending, epoch).await
}

/// Whether two records are the same delivery: the triple the merge and the
/// outbox use.
fn same_record(a: &NoteRecord, b: &NoteRecord) -> bool {
    a.id == b.id && a.lamport == b.lamport && a.device == b.device
}

/// Sends records through the Status transport, oldest first, and settles the
/// accepted ones.
///
/// # Errors
/// `Backend` when the messenger is not running; `Io` when the outbox cannot be
/// written; `Internal` when the chain cannot be resolved.
///
/// # Remarks
/// The outbox belongs to the profile that was signed in when the store was
/// opened. If the session changes mid-flush, the remaining records must not
/// travel through the new profile's transport: they stay queued for the next
/// sign-in of their owner (at-least-once; the merge rule makes a repeat
/// harmless).
async fn flush_status(store: &Store, records: &[NoteRecord], epoch: u64) -> AppResult<usize> {
    let key = public_key().await?;
    let topic = topic_for(&key);
    let (community, chat) = resolved_transport(&key, &topic).await?;
    let mut sent = Vec::new();
    let mut failure = None;
    for record in records {
        if crate::session::epoch() != epoch {
            failure = Some(AppError::config("notes: session changed during flush"));
            break;
        }
        match send_record(&chat, &community, record).await {
            Ok(()) => sent.push(record.clone()),
            Err(e) => {
                failure = Some(e);
                break;
            }
        }
    }
    let count = sent.len();
    if count > 0 {
        store.settle(&sent)?;
    }
    tracing::info!(sent = count, transport = "status", "notes: flushed");
    match failure {
        Some(e) => Err(e),
        None => Ok(count),
    }
}

/// Sends the outbox with the application's store.
///
/// # Errors
/// As [`flush_store`].
pub async fn flush() -> AppResult<usize> {
    let store = Store::open()?;
    flush_store(&store).await
}

/// Pulls the channel history and merges new records into the local log.
///
/// Both chats are asked for older messages first (the mailserver answer arrives
/// later as a signal), then every page of the notes channel is read and merged.
///
/// # Errors
/// `Backend` when the messenger is not running, `Io` when the log cannot be written.
pub async fn pull(store: &Store) -> AppResult<SyncReport> {
    let epoch = crate::session::epoch();
    let key = public_key().await?;
    let topic = topic_for(&key);
    let (community, chat) = resolved_transport(&key, &topic).await?;
    fetch_history(&topic);
    fetch_history(&chat);
    let messages = chat_messages(&chat).await?;
    let mut incoming = records_in(&messages);

    // The Logos transport is read on every pull while its client is open, so a
    // record written there on another device shows up next to the Status ones.
    if crate::notes_logos::available() {
        match tokio::task::spawn_blocking(crate::notes_logos::records_blocking).await {
            Ok(Ok(records)) => incoming.extend(records),
            Ok(Err(e)) => tracing::warn!(error = %e.message, "notes: logos pull failed"),
            Err(e) => tracing::warn!(error = %e, "notes: logos pull panicked"),
        }
    }

    if crate::session::epoch() != epoch || !store.is_current() {
        // The history was read for a profile that is no longer signed in; its
        // records must not land in another profile's log.
        return Err(AppError::config("notes: session changed during pull"));
    }

    let mut known: std::collections::HashSet<(String, u64, String)> = store
        .records()?
        .into_iter()
        .map(|r| (r.id, r.lamport, r.device))
        .collect();
    // A record may arrive through both transports (or twice from one): keep one.
    let fresh: Vec<NoteRecord> = incoming
        .into_iter()
        .filter(|r| known.insert((r.id.clone(), r.lamport, r.device.clone())))
        .collect();
    let added = fresh.len();
    if added > 0 {
        store.append_all(fresh)?;
    }
    tracing::info!(added, community = %community, "notes: pulled");
    Ok(SyncReport { added, community })
}

/// The notes chats of the signed-in profile, without creating or fetching anything.
///
/// # Errors
/// `Backend` when the messenger is not running.
///
/// # Remarks
/// The records are JSON messages in a community channel, and the pointer is a
/// message in a public chat: both are ordinary chats to status-go, so the chat list
/// showed them — raw records with a "Comment" button. The list hides them by the
/// ids this returns.
///
/// Read-only on purpose: [`ensure_community`] creates the chat and the community,
/// and running it for every user who opens the chat list would create a Notes
/// community for people who never used Notes. The pointer is read from the local
/// history; before the first pull it may be absent, and so is the community then
/// — nothing of it is in the list yet either.
pub async fn transport() -> AppResult<Transport> {
    let key = public_key().await?;
    let topic = topic_for(&key);
    watch_chat(&key, &topic);
    // No chat yet means no pointer; it is not an error for the caller.
    let community = match chat_messages(&topic).await {
        Ok(messages) => pointer_in(&messages),
        Err(_) => None,
    };
    Ok(Transport { topic, community })
}

// ---------- Core commands ----------

/// A note as the editor submits it. An empty `id` creates a new note.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct NoteInput {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub color: String,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// Trims and de-duplicates the submitted tags (case-insensitive) and limits the
/// colour to the palette the interface knows how to show.
fn normalize_fields(color: &str, tags: &[String]) -> (String, Vec<String>) {
    let mut clean: Vec<String> = Vec::new();
    for raw in tags {
        let tag = raw.trim();
        if !tag.is_empty() && !clean.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            clean.push(tag.to_string());
        }
    }
    let color = color.trim();
    let color = if crate::notes::is_color(color) {
        color.to_string()
    } else {
        String::new()
    };
    (color, clean)
}

/// Appends the record for an editor submission to the local log.
///
/// Does not queue or send: the caller decides what to do with the returned
/// record, which also keeps the logic testable without a messenger.
fn save_note(store: &Store, input: NoteInput) -> AppResult<NoteRecord> {
    let (color, tags) = normalize_fields(&input.color, &input.tags);
    let requested = input.id.trim().to_string();
    let edits_existing =
        !requested.is_empty() && store.records()?.iter().any(|r| r.id == requested);
    let id = if requested.is_empty() {
        crate::notes::new_id()
    } else {
        requested
    };
    let record = NoteRecord {
        v: crate::notes::FORMAT_VERSION,
        op: if edits_existing {
            crate::notes::OP_UPDATE
        } else {
            crate::notes::OP_ADD
        }
        .to_string(),
        id,
        title: input.title,
        body: input.body,
        lamport: store.next_lamport()?,
        device: store.device_id()?,
        ts: now_ms(),
        tags,
        color,
    };
    store.append(record)
}

/// Appends a tombstone for a note.
fn delete_note(store: &Store, id: &str) -> AppResult<NoteRecord> {
    let id = id.trim();
    if id.is_empty() {
        return Err(AppError::config("notes: id is required"));
    }
    let record = NoteRecord {
        v: crate::notes::FORMAT_VERSION,
        op: crate::notes::OP_DELETE.to_string(),
        id: id.to_string(),
        title: String::new(),
        body: String::new(),
        lamport: store.next_lamport()?,
        device: store.device_id()?,
        ts: now_ms(),
        tags: Vec::new(),
        color: String::new(),
    };
    store.append(record)
}

/// Queues a record for the notes channel and starts a flush in the background.
///
/// # Remarks
/// The outbox write is synchronous: the record must be durable before the
/// command returns, or a crash right after `notes_put` would lose the delivery
/// even though the interface saw success. The network part is spawned — sending
/// inside the command would hold the interface on connectivity. A failed flush
/// leaves the record queued; the next write, refresh or live signal retries it.
fn queue_push(store: &Store, record: NoteRecord) {
    if let Err(e) = store.queue(record) {
        tracing::warn!(error = %e.message, "notes: outbox write failed");
        return;
    }
    tauri::async_runtime::spawn(async move {
        if let Err(e) = flush().await {
            tracing::warn!(error = %e.message, "notes: flush failed");
        }
    });
}

/// Tells the interface that the notes changed (a write or a pull merged records).
fn emit_changed() {
    if let Some(handle) = crate::app_handle() {
        use tauri::Emitter;
        if let Err(e) = handle.emit(EVENT_CHANGED, ()) {
            tracing::warn!(error = %e, "notes: cannot emit the change event");
        }
    }
}

/// Chat ids a `messages.new` signal reports; empty for any other signal.
fn signal_chat_ids(raw: &str) -> Vec<String> {
    let Ok(parsed) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    if parsed.get("type").and_then(Value::as_str) != Some("messages.new") {
        return Vec::new();
    }
    let Some(event) = parsed.get("event") else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for field in ["messages", "removedMessages"] {
        if let Some(list) = event.get(field).and_then(Value::as_array) {
            for item in list {
                if let Some(chat) = item.get("chatId").and_then(Value::as_str) {
                    ids.push(chat.to_string());
                }
            }
        }
    }
    ids
}

/// Whether a live refresh is already scheduled; a burst of signals costs one pull.
static REFRESH_PENDING: AtomicBool = AtomicBool::new(false);

fn schedule_refresh() {
    if REFRESH_PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(LIVE_REFRESH_DELAY).await;
        REFRESH_PENDING.store(false, Ordering::SeqCst);
        let Ok(store) = Store::open() else {
            return;
        };
        match pull(&store).await {
            Ok(report) if report.added > 0 => emit_changed(),
            Ok(_) => {}
            Err(e) => tracing::debug!(error = %e.message, "notes: live refresh skipped"),
        }
    });
}

fn note_signal(raw: &str) {
    if signal_chat_ids(raw).iter().any(|id| is_watched(id)) {
        schedule_refresh();
    }
}

/// The (event, channel) of a `chat-changed` payload worth a notes refresh.
fn logos_signal(payload: &str) -> Option<(String, String)> {
    let parsed: Value = serde_json::from_str(payload).ok()?;
    if parsed.get("backend").and_then(Value::as_str) != Some("logos") {
        return None;
    }
    let event = parsed.get("event").and_then(Value::as_str)?;
    if !matches!(event, "received" | "started" | "members") {
        return None;
    }
    let channel = parsed.get("channel_id").and_then(Value::as_str)?;
    Some((event.to_string(), channel.to_string()))
}

/// Handles a `chat-changed` event of the Logos adapter: a message in the notes
/// group schedules a pull; a membership change sends the whole log again, so a
/// device that has just joined receives the history (MLS gives a new member
/// only the messages sent after it joined).
fn note_logos_signal(payload: &str) {
    let Some((event, channel)) = logos_signal(payload) else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let is_notes = tokio::task::spawn_blocking(move || {
            crate::chat::logos::group_description_blocking(&channel)
                .ok()
                .flatten()
                .is_some_and(|desc| desc == crate::notes_logos::GROUP_MARKER)
        })
        .await
        .unwrap_or(false);
        if !is_notes {
            return;
        }
        if event == "members"
            && let Ok(store) = Store::open()
        {
            match store.requeue_all() {
                Ok(()) => {
                    if let Err(e) = flush().await {
                        tracing::warn!(error = %e.message, "notes: requeue flush failed");
                    }
                }
                Err(e) => tracing::warn!(error = %e.message, "notes: requeue failed"),
            }
        }
        schedule_refresh();
    });
}

/// Starts watching for notes in both transports.
///
/// Called once at application start. A `messages.new` signal for the personal
/// chat or the notes channel schedules a pull shortly after it, so a record
/// written on another device shows up without the user doing anything; a
/// `chat-changed` event of the Logos adapter does the same for the notes group.
pub fn start_watcher() {
    let mut rx = crate::core::inprocess::subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(raw) => note_signal(&raw),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    if let Some(handle) = crate::app_handle() {
        use tauri::Listener;
        handle.listen("chat-changed", |event| {
            note_logos_signal(event.payload());
        });
    }
}

/// The notes of the signed-in profile: every record merged by note id, newest
/// first. Tombstones are included with `deleted: true`.
///
/// # Errors
/// `Config` when no profile is signed in; `Io` when the log cannot be read.
#[tauri::command]
pub async fn notes_list() -> AppResult<Vec<Note>> {
    Store::open()?.notes()
}

/// Creates or updates a note, queues the record and returns it.
///
/// # Errors
/// `Config` when no profile is signed in; `Io` when the log or the outbox cannot
/// be written.
#[tauri::command]
pub async fn notes_put(input: NoteInput) -> AppResult<NoteRecord> {
    let store = Store::open()?;
    let saved = save_note(&store, input)?;
    queue_push(&store, saved.clone());
    emit_changed();
    Ok(saved)
}

/// Deletes a note by appending a tombstone; returns the tombstone record.
///
/// # Errors
/// `Config` when the id is empty or no profile is signed in; `Io` when the log
/// or the outbox cannot be written.
#[tauri::command]
pub async fn notes_remove(id: String) -> AppResult<NoteRecord> {
    let store = Store::open()?;
    let saved = delete_note(&store, &id)?;
    queue_push(&store, saved.clone());
    emit_changed();
    Ok(saved)
}

/// Brings the notes up to date: sends the outbox, asks for history and pulls
/// every page of both chats. Called by the section on open — there is no sync
/// button.
///
/// # Errors
/// `Config` when no profile is signed in; `Backend` when the messenger is not
/// running; `Io` when a file cannot be written.
///
/// # Remarks
/// A failed flush is logged rather than returned: the records stay queued, and
/// the pull half is still worth attempting. The flush comes first so a note
/// written while the network was down reaches the channel before this device
/// reads it back from there.
#[tauri::command]
pub async fn notes_refresh() -> AppResult<SyncReport> {
    let store = Store::open()?;
    if let Err(e) = flush_store(&store).await {
        tracing::warn!(error = %e.message, "notes: flush failed");
    }
    let report = pull(&store).await?;
    if report.added > 0 {
        emit_changed();
    }
    Ok(report)
}

/// Adds another device (its Logos address) to the Logos notes group.
///
/// The group is created on the first call. Once the address is added, the
/// other device reads and writes the same notes with no further steps.
///
/// # Errors
/// `Config` for an address that is not a Logos address or a closed Logos
/// client; `Backend` when logos-chat refuses the add.
#[tauri::command]
pub async fn notes_logos_add_device(address: String) -> AppResult<()> {
    tokio::task::spawn_blocking(move || crate::notes_logos::add_device_blocking(address))
        .await
        .map_err(|e| AppError::internal(format!("notes: logos add device panicked: {e}")))?
}

/// The notes chats of the signed-in profile, for the chat list to hide.
///
/// # Errors
/// `Backend` when the messenger is not running.
#[tauri::command]
pub async fn notes_transport_command() -> AppResult<Transport> {
    transport().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{OP_ADD, OP_DELETE, OP_UPDATE};

    #[test]
    fn the_pointer_is_found_among_other_messages() {
        let id = "0x0358b8fe0cdc42d25578ae25345b9cdae693576615b9c8d8ac28459f5095f44af0";
        let messages = vec![
            json!({"text": "hello"}),
            json!({"contentType": 11}),
            json!({"text": format!("notes-community:{id}")}),
        ];
        assert_eq!(pointer_in(&messages), Some(id.to_string()));
        assert_eq!(pointer_in(&[json!({"text": "hello"})]), None);
        assert_eq!(pointer_in(&[]), None);
    }

    #[test]
    fn the_topic_depends_only_on_the_key() {
        let a = topic_for("0x04abcd");
        assert_eq!(a, topic_for("0x04abcd"));
        assert_ne!(a, topic_for("0x04abce"));
        assert_eq!(a.len(), 66);
        // Pinned on purpose: the topic is how two devices find each other with no
        // exchange. A change here is a protocol change — old and new builds would
        // stop seeing the same chat, and the integration test computes it in shell.
        assert_eq!(
            a,
            "0x0d7de520cb10adc3b8b01af19a2ac7218f4a339e347bdf26e96a97b122948bb2"
        );
    }

    #[test]
    fn a_pointer_is_read_and_garbage_is_ignored() {
        let id = "0x025aa10211bf494d03a7e4fead2feaea3cf3f83955e596e14ab7186d8f4adbe699";
        assert_eq!(
            pointer_of(&format!("notes-community:{id}")),
            Some(id.to_string())
        );
        assert_eq!(
            pointer_of(&format!("notes-community:{id} trailing")),
            Some(id.to_string())
        );
        assert_eq!(pointer_of("notes-community:"), None);
        assert_eq!(pointer_of("notes-community:0xzz"), None);
        assert_eq!(pointer_of("hello"), None);
    }

    #[test]
    fn only_records_are_taken_from_a_chat() {
        let messages = vec![
            json!({"text": "notes-community:0x02aa"}),
            json!({"text": r#"{"v":1,"op":"add","id":"n1","title":"t","body":"b","lamport":1,"device":"d1","ts":5}"#}),
            json!({"text": "just a message"}),
            json!({"text": r#"{"v":3,"op":"add","id":"n2","lamport":1,"device":"d1"}"#}),
            json!({"contentType": 11}),
        ];
        let records = records_in(&messages);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, "n1");
    }

    #[test]
    fn a_chat_changed_signal_names_the_event_and_the_channel() {
        let received =
            json!({"backend": "logos", "event": "received", "channel_id": "c1"}).to_string();
        assert_eq!(
            logos_signal(&received),
            Some(("received".to_string(), "c1".to_string()))
        );
        let members =
            json!({"backend": "logos", "event": "members", "channel_id": "c1"}).to_string();
        assert_eq!(
            logos_signal(&members),
            Some(("members".to_string(), "c1".to_string()))
        );
        // Sent and delivered are our own sends: nothing to pull.
        assert!(
            logos_signal(
                &json!({"backend": "logos", "event": "sent", "channel_id": "c1"}).to_string()
            )
            .is_none()
        );
        assert!(
            logos_signal(
                &json!({"backend": "logos", "event": "delivered", "channel_id": "c1"}).to_string()
            )
            .is_none()
        );
        // Another backend, a missing channel or garbage: ignored.
        assert!(
            logos_signal(
                &json!({"backend": "status", "event": "received", "channel_id": "c1"}).to_string()
            )
            .is_none()
        );
        assert!(
            logos_signal(&json!({"backend": "logos", "event": "received"}).to_string()).is_none()
        );
        assert!(logos_signal("not json").is_none());
    }

    #[test]
    fn a_messages_new_signal_names_its_chats_and_other_signals_do_not() {
        let raw = json!({
            "type": "messages.new",
            "event": {
                "messages": [{"chatId": "0xchat1"}, {"chatId": "0xchat2"}],
                "removedMessages": [{"chatId": "0xchat3", "messageId": "m1"}],
            },
        })
        .to_string();
        assert_eq!(signal_chat_ids(&raw), vec!["0xchat1", "0xchat2", "0xchat3"]);
        let other = json!({"type": "node.login", "event": {"messages": [{"chatId": "x"}]}});
        assert!(signal_chat_ids(&other.to_string()).is_empty());
        assert!(signal_chat_ids("not json").is_empty());
    }

    #[tokio::test]
    async fn an_empty_outbox_touches_nothing() {
        let dir = std::env::temp_dir().join(format!("stauri-notes-flush-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::at(&dir);
        // No profile, no messenger: an empty outbox must not try to reach either.
        assert_eq!(flush_store(&store).await.unwrap(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_note_round_trips_through_the_core_commands_logic() {
        let dir = std::env::temp_dir().join(format!("stauri-notes-core-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::at(&dir);

        let added = save_note(
            &store,
            NoteInput {
                title: "milk".into(),
                body: "2 l".into(),
                tags: vec![" Food ".into(), "food".into(), "".into()],
                color: "green".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(added.op, OP_ADD);
        assert_eq!(added.tags, vec!["Food"]);
        assert_eq!(added.color, "green");

        let listed = store.notes().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "milk");

        let edited = save_note(
            &store,
            NoteInput {
                id: added.id.clone(),
                title: "milk".into(),
                body: "1 l".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(edited.op, OP_UPDATE, "an existing id is an update");
        assert_eq!(edited.lamport, added.lamport + 1);

        let removed = delete_note(&store, &added.id).unwrap();
        assert_eq!(removed.op, OP_DELETE);
        let listed = store.notes().unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].deleted);

        // An unknown colour falls back to none; an empty id is refused for delete.
        let bogus = save_note(
            &store,
            NoteInput {
                title: "bogus".into(),
                color: "chartreuse".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(bogus.color, "");
        assert!(delete_note(&store, "  ").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
