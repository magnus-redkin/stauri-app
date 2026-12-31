//! Messaging domain model: channels and messages common to Status and Logos.
//!
//! The UI and the rest of the backend work with this model only. The format of a
//! channel — old Status through status-go, new Logos through the embedded
//! `logos-chat` — is chosen by the adapter behind the commands, not by the user:
//! both normalise into the same [`Channel`] and [`Message`].
//!
//! Domain: a channel is a Logos group (or a Status channel / community channel);
//! a 1:1 chat is a direct channel. Communities are a grouping of channels (the
//! Status community id travels in `community_id`). Roles, BLP labels and the
//! special mode are not part of Messaging.

pub mod logos;
pub mod logos_store;
pub mod status;

use serde::{Deserialize, Serialize};

use crate::core::error::{AppError, AppResult};
use logos::LogosInfo;

/// Which transport a channel lives on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatBackend {
    /// Old format: status-go messaging (`wakuext_*`).
    Status,
    /// New format: the embedded `logos-chat` library.
    Logos,
}

/// Direct (1:1) or group (a channel).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelKind {
    Direct,
    Group,
}

/// One conversation as the interface sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub backend: ChatBackend,
    pub kind: ChannelKind,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// Participant keys when the transport reports them; for a direct channel of
    /// Status this is the peer key.
    #[serde(default)]
    pub members: Vec<String>,
    /// The channel can be posted to now.
    pub live: bool,
    /// Readable history only (a previous session in `libchat`).
    pub history_only: bool,
    /// Shown in the normal list; Status can hide a chat with `deactivateChat`.
    pub active: bool,
    pub muted: bool,
    /// Unread messages count, when the transport reports one.
    pub unread_count: u32,
    /// Community id of the format the channel comes from, when it has one.
    pub community_id: Option<String>,
}

/// One message as the interface sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub channel_id: String,
    /// Sender key, or `"me"` for a local echo.
    pub sender: String,
    pub content: String,
    /// Milliseconds since the Unix epoch.
    pub timestamp_ms: u64,
    /// The message reached at least one participant (Status `delivered`).
    pub delivered: bool,
    /// Sent by the signed-in profile.
    pub from_self: bool,
    /// The text was replaced after sending (Status `editedAt`). The Logos
    /// format has no edit operation yet, so it is always `false` there.
    #[serde(default)]
    pub edited: bool,
}

/// One page of a channel's history, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagesPage {
    pub messages: Vec<Message>,
    /// Cursor of the next, older page; empty when the history ends.
    pub cursor: String,
}

/// Channels of the signed-in profile in both formats: Status first, then Logos
/// when its client is open. The user does not choose the format; each channel
/// carries its `backend`.
///
/// # Errors
/// `Backend` when the Status messenger is not running or refuses the request;
/// `Config` when no profile is signed in.
#[tauri::command]
pub async fn messaging_channels() -> AppResult<Vec<Channel>> {
    let mut channels = status::list_channels().await?;
    let logos_channels = tokio::task::spawn_blocking(logos::list_channels_blocking)
        .await
        .map_err(|e| AppError::internal(format!("logos channels panicked: {e}")))??;
    channels.extend(logos_channels);
    // The Logos Notes group is a transport, not a conversation the user reads.
    channels.retain(|c| !crate::notes_logos::is_notes_channel(c));
    Ok(channels)
}

/// Messages of one channel, newest first.
///
/// `cursor` is empty for the first page; `limit` is clamped to 1..=200. A Logos
/// channel is answered from the adapter's `app.db`; a Status channel through
/// status-go.
///
/// # Errors
/// `Backend` when the messenger is not running or refuses the request.
#[tauri::command]
pub async fn messaging_messages(
    channel_id: String,
    limit: Option<u32>,
    cursor: Option<String>,
) -> AppResult<MessagesPage> {
    let limit = limit.unwrap_or(20).clamp(1, 200);
    let id = channel_id.clone();
    let is_logos = tokio::task::spawn_blocking(move || logos::owns_channel_blocking(&id))
        .await
        .map_err(|e| AppError::internal(format!("logos channel check panicked: {e}")))?;
    if is_logos {
        return tokio::task::spawn_blocking(move || {
            logos::messages_blocking(&channel_id, limit as usize)
        })
        .await
        .map_err(|e| AppError::internal(format!("logos messages panicked: {e}")))?;
    }
    status::messages(&channel_id, limit, &cursor.unwrap_or_default()).await
}

/// Runs `f` on a fresh OS thread with no tokio runtime context and waits for
/// its result.
///
/// `embedded-logos-delivery` refuses to start its node when
/// `tokio::runtime::Handle::try_current()` is set — and `spawn_blocking` threads
/// still carry the handle, so the client would never open from there. The node
/// builds its own runtime and blocks while connecting, hence a plain thread.
async fn run_outside_tokio<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> AppResult<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("logos-worker".into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| AppError::internal(format!("cannot spawn a Logos thread: {e}")))?;
    rx.await
        .map_err(|e| AppError::internal(format!("the Logos thread stopped: {e}")))
}

/// Opens the embedded Logos client of the signed-in profile.
///
/// The database key is derived from the profile password; the key never leaves
/// this process and is never logged.
///
/// # Errors
/// `Config` when no profile is signed in or the password is empty; `Io`/`Backend`
/// when the profile directory, database or node cannot be opened.
#[tauri::command]
pub async fn logos_open(password: String) -> AppResult<LogosInfo> {
    let words = crate::core::seed::profile_words().await?;
    let seed = logos::derive_account_seed(&words);
    run_outside_tokio(move || logos::open_blocking(password, seed)).await?
}

/// Closes the embedded Logos client, if open.
#[tauri::command]
pub async fn logos_close() {
    let _ = run_outside_tokio(logos::close_blocking).await;
}

/// Info of the open Logos client: address, installation, preset; `null` when
/// the client is closed.
#[tauri::command]
pub async fn logos_status() -> Option<LogosInfo> {
    logos::status()
}

/// Whether `peer` is a Logos address: the hex of a 32-byte Ed25519 key, exactly
/// 64 hex digits without a `0x` prefix (`logos_chat` displays it that way).
/// Status keys and community ids carry `0x` or the multibase `z` prefix, so the
/// two formats do not overlap.
pub fn is_logos_address(peer: &str) -> bool {
    let value = peer.trim();
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn is_logos_channel(channel_id: String) -> AppResult<bool> {
    tokio::task::spawn_blocking(move || logos::owns_channel_blocking(&channel_id))
        .await
        .map_err(|e| AppError::internal(format!("logos channel check panicked: {e}")))
}

/// Sends a text message to a channel of either format and returns the sent
/// message. `community_id` and `response_to` are the Status comment fields: a
/// Logos channel takes only the text.
///
/// # Errors
/// `Config` for an empty or overlong text, or a closed Logos client; `Backend`
/// when the messenger of the channel refuses the send.
#[tauri::command]
pub async fn messaging_send(
    channel_id: String,
    text: String,
    community_id: Option<String>,
    response_to: Option<String>,
) -> AppResult<Message> {
    if is_logos_channel(channel_id.clone()).await? {
        let own = logos::status().map(|info| info.address).unwrap_or_default();
        let id_channel = channel_id.clone();
        let sent_text = text.clone();
        let id = tokio::task::spawn_blocking(move || {
            logos::send_message_blocking(id_channel, sent_text)
        })
        .await
        .map_err(|e| AppError::internal(format!("logos send panicked: {e}")))??;
        return Ok(Message {
            id,
            channel_id,
            sender: own,
            content: text,
            timestamp_ms: logos_store::now_ms().max(0) as u64,
            delivered: false,
            from_self: true,
            edited: false,
        });
    }
    status::send_message(
        &channel_id,
        &text,
        community_id.as_deref().unwrap_or(""),
        response_to.as_deref().unwrap_or(""),
    )
    .await
}

/// Creates a direct chat with `peer`. An address of the new format (64 hex
/// digits) opens a Logos direct conversation; any other key is a Status key and
/// sends a contact request.
///
/// # Errors
/// `Config` for an empty or malformed peer; `Backend` when the messenger refuses
/// the creation.
#[tauri::command]
pub async fn messaging_create_direct(peer: String) -> AppResult<Channel> {
    let peer = peer.trim().to_string();
    if peer.is_empty() {
        return Err(AppError::config("peer is required"));
    }
    if is_logos_address(&peer) {
        return tokio::task::spawn_blocking(move || logos::create_direct_blocking(peer))
            .await
            .map_err(|e| AppError::internal(format!("logos direct panicked: {e}")))?;
    }
    status::create_direct(&peer).await
}

/// Creates a new-format channel: a Logos group with `name` and `description`,
/// and, when given, with `members` (Logos addresses) added right away.
///
/// # Errors
/// `Config` for an empty name or a closed Logos client; `Backend` when
/// logos-chat refuses the creation or the member add.
#[tauri::command]
pub async fn messaging_create_group(
    name: String,
    description: String,
    members: Option<Vec<String>>,
) -> AppResult<Channel> {
    let members = members.unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        let channel = logos::create_group_blocking(name, description)?;
        if members.is_empty() {
            return Ok(channel);
        }
        let id = channel.id.clone();
        logos::add_members_blocking(id.clone(), members)?;
        Ok(logos::list_channels_blocking()
            .ok()
            .and_then(|list| list.into_iter().find(|c| c.id == id))
            .unwrap_or(channel))
    })
    .await
    .map_err(|e| AppError::internal(format!("logos group panicked: {e}")))?
}

/// Creates an old-format channel: a Status community holding a single channel
/// (the AKK scheme). `kind` is `news`, `request` or `issues`.
///
/// # Errors
/// `Config` for an empty or overlong name/description or an unknown kind;
/// `Backend` when the messenger is not running or refuses the creation.
#[tauri::command]
pub async fn messaging_create_status_channel(
    name: String,
    description: String,
    kind: String,
) -> AppResult<Channel> {
    status::create_channel(&name, &description, &kind).await
}

/// Adds members (Logos addresses) to a group. Only the new format has this:
/// a Status channel is joined by invite link or a join request.
///
/// # Errors
/// `Config` for an empty list, a closed Logos client or a Status channel;
/// `Backend` when logos-chat refuses the add.
#[tauri::command]
pub async fn messaging_add_members(channel_id: String, members: Vec<String>) -> AppResult<()> {
    if !is_logos_channel(channel_id.clone()).await? {
        return Err(AppError::config(
            "adding members is supported only for Logos channels",
        ));
    }
    tokio::task::spawn_blocking(move || logos::add_members_blocking(channel_id, members))
        .await
        .map_err(|e| AppError::internal(format!("logos add members panicked: {e}")))?
}

/// Replaces the text of a message of the signed-in profile and returns the
/// updated message. Only Status messages can be edited: the Logos format has
/// no edit operation yet.
///
/// # Errors
/// `Config` for an empty text or a Logos channel; `Backend` when the messenger
/// refuses the edit (not the author, unsupported content).
#[tauri::command]
pub async fn messaging_edit_message(
    channel_id: String,
    message_id: String,
    text: String,
) -> AppResult<Message> {
    if is_logos_channel(channel_id.clone()).await? {
        return Err(AppError::config(
            "editing is supported only for Status messages",
        ));
    }
    status::edit_message(&channel_id, &message_id, &text).await
}

/// Deletes a message: for everyone when `for_everyone` is set, otherwise hides
/// it on this profile's devices only. Only Status messages can be deleted: the
/// Logos format has no delete operation yet.
///
/// # Errors
/// `Config` for a Logos channel; `Backend` when the messenger refuses the
/// deletion (not the author or a moderator, unsupported content).
#[tauri::command]
pub async fn messaging_delete_message(
    channel_id: String,
    message_id: String,
    for_everyone: bool,
) -> AppResult<()> {
    if is_logos_channel(channel_id.clone()).await? {
        return Err(AppError::config(
            "deleting is supported only for Status messages",
        ));
    }
    status::delete_message(&channel_id, &message_id, for_everyone).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_serialises_with_lowercase_backend_and_kind() {
        let channel = Channel {
            id: "0x1".into(),
            backend: ChatBackend::Status,
            kind: ChannelKind::Direct,
            title: "Alice".into(),
            description: String::new(),
            members: vec!["0xpeer".into()],
            live: true,
            history_only: false,
            active: true,
            muted: false,
            unread_count: 0,
            community_id: None,
        };
        let value = serde_json::to_value(&channel).unwrap();
        assert_eq!(value["backend"], "status");
        assert_eq!(value["kind"], "direct");
        assert_eq!(value["history_only"], false);
        let back: Channel = serde_json::from_value(value).unwrap();
        assert_eq!(back, channel);
    }

    #[test]
    fn the_logos_worker_thread_is_outside_any_tokio_runtime() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (blocking_has_rt, worker_has_rt) = rt.block_on(async {
            // A spawn_blocking thread keeps the runtime handle: that is why
            // open_blocking must not run there. The worker thread has none.
            let blocking =
                tokio::task::spawn_blocking(|| tokio::runtime::Handle::try_current().is_ok())
                    .await
                    .unwrap();
            let worker = run_outside_tokio(|| tokio::runtime::Handle::try_current().is_ok())
                .await
                .unwrap();
            (blocking, worker)
        });
        assert!(blocking_has_rt, "spawn_blocking keeps the runtime handle");
        assert!(!worker_has_rt, "the Logos worker thread has no runtime");
    }

    #[test]
    fn a_logos_address_is_64_hex_digits_and_status_keys_are_not() {
        // A Logos address is the hex of a 32-byte Ed25519 key, no prefix.
        assert!(is_logos_address(&"ab".repeat(32)));
        assert!(is_logos_address(&format!(" {} ", "01".repeat(32))));
        // Status keys (compressed 33 bytes with 0x, base58botc) and community ids
        // (0x + 32 bytes) are not Logos addresses.
        assert!(!is_logos_address(&format!("0x03{}", "ab".repeat(32))));
        assert!(!is_logos_address(&format!("0x{}", "ab".repeat(32))));
        assert!(!is_logos_address(
            "zQ3shuaXi1bQ6iVowkgm6eUtt5PPToUUpifePDvereeupioks"
        ));
        assert!(!is_logos_address(""));
        assert!(!is_logos_address(&"zz".repeat(32)));
        assert!(!is_logos_address(&"ab".repeat(31)));
        assert!(!is_logos_address(&"ab".repeat(33)));
    }

    #[test]
    fn a_message_round_trips_and_keeps_its_flags() {
        let message = Message {
            id: "m1".into(),
            channel_id: "c1".into(),
            sender: "0xkey".into(),
            content: "hi".into(),
            timestamp_ms: 1_700_000_000_000,
            delivered: true,
            from_self: false,
            edited: true,
        };
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(value["from_self"], false);
        assert_eq!(value["delivered"], true);
        assert_eq!(value["edited"], true);
        let back: Message = serde_json::from_value(value).unwrap();
        assert_eq!(back, message);
    }
}
