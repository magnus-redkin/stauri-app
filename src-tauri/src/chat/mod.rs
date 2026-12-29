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
    tokio::task::spawn_blocking(move || logos::open_blocking(password))
        .await
        .map_err(|e| AppError::internal(format!("logos open panicked: {e}")))?
}

/// Closes the embedded Logos client, if open.
#[tauri::command]
pub async fn logos_close() {
    let _ = tokio::task::spawn_blocking(logos::close_blocking).await;
}

/// Info of the open Logos client: address, installation, preset; `null` when
/// the client is closed.
#[tauri::command]
pub async fn logos_status() -> Option<LogosInfo> {
    logos::status()
}

/// Sends a text message to a Logos channel; returns the message id.
///
/// # Errors
/// `Config` for an empty or overlong text or a closed client; `Backend` when
/// logos-chat refuses to send.
#[tauri::command]
pub async fn logos_send_message(channel_id: String, text: String) -> AppResult<String> {
    tokio::task::spawn_blocking(move || logos::send_message_blocking(channel_id, text))
        .await
        .map_err(|e| AppError::internal(format!("logos send panicked: {e}")))?
}

/// Creates a direct Logos conversation with `peer` (a Logos address).
///
/// # Errors
/// `Config` for a closed client; `Backend` when logos-chat refuses the address
/// or the creation.
#[tauri::command]
pub async fn logos_create_direct(peer: String) -> AppResult<Channel> {
    tokio::task::spawn_blocking(move || logos::create_direct_blocking(peer))
        .await
        .map_err(|e| AppError::internal(format!("logos direct panicked: {e}")))?
}

/// Creates a Logos group (channel) with only this installation as a member.
///
/// # Errors
/// `Config` for an empty name or a closed client; `Backend` when logos-chat
/// refuses the creation.
#[tauri::command]
pub async fn logos_create_group(name: String, description: String) -> AppResult<Channel> {
    tokio::task::spawn_blocking(move || logos::create_group_blocking(name, description))
        .await
        .map_err(|e| AppError::internal(format!("logos group panicked: {e}")))?
}

/// Adds members (Logos addresses) to a Logos group.
///
/// # Errors
/// `Config` for an empty list or a closed client; `Backend` when logos-chat
/// refuses the add.
#[tauri::command]
pub async fn logos_add_members(channel_id: String, members: Vec<String>) -> AppResult<()> {
    tokio::task::spawn_blocking(move || logos::add_members_blocking(channel_id, members))
        .await
        .map_err(|e| AppError::internal(format!("logos add members panicked: {e}")))?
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
    fn a_message_round_trips_and_keeps_its_flags() {
        let message = Message {
            id: "m1".into(),
            channel_id: "c1".into(),
            sender: "0xkey".into(),
            content: "hi".into(),
            timestamp_ms: 1_700_000_000_000,
            delivered: true,
            from_self: false,
        };
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(value["from_self"], false);
        assert_eq!(value["delivered"], true);
        let back: Message = serde_json::from_value(value).unwrap();
        assert_eq!(back, message);
    }
}
