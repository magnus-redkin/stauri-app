//! The Status adapter of Messaging: status-go chats and messages normalised into
//! the domain model of [`crate::chat`].
//!
//! Reads (`wakuext_chats`, `wakuext_chatMessages`) and writes (`wakuext_sendChatMessage`,
//! `wakuext_sendContactRequest`, `wakuext_createCommunity`) are normalised the same
//! way. Pure helpers (key forms, request bodies, response parsing) are covered by
//! unit tests without a running backend.

use std::time::Duration;

use serde_json::{Value, json};

use crate::chat::logos_store::now_ms;
use crate::chat::{Channel, ChannelKind, ChatBackend, Message, MessagesPage};
use crate::core::backend::Backend;
use crate::core::error::{AppError, AppResult};

/// Timeout of one status-go RPC call made by the adapter. Without it a hung call
/// would hold the channel list forever.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// Message sent with a contact request; the same default text the chat UI used.
const CONTACT_REQUEST_TEXT: &str = "Hi! Please add me as a contact.";

/// Multicodec prefix of a secp256k1 public key in multibase base58btc (`zQ3…`),
/// the form status-go expects in `wakuext_sendContactRequest` (mirrors
/// `SECP256K1_PUB_PREFIX` in `src/lib/status/invite.ts`).
const SECP256K1_PUB_PREFIX: [u8; 2] = [0xe7, 0x01];

/// Limits status-go enforces on a community name and description, in UTF-8 bytes
/// (see `CHANNEL_NAME_MAX`/`CHANNEL_DESCRIPTION_MAX` in `src/lib/status/akk.ts`).
const CHANNEL_NAME_MAX: usize = 30;
const CHANNEL_DESCRIPTION_MAX: usize = 140;

async fn call(method: &str, params: Value) -> AppResult<Value> {
    Backend::new()
        .call_with_timeout(method, params, CALL_TIMEOUT)
        .await
}

/// The X coordinate of a public key, whatever form the key is in.
///
/// status-go uses both forms: a direct chat is identified by the uncompressed key
/// (`0x04…`, 65 bytes), while a channel message's `from` is the compressed one
/// (`0x02…`/`0x03…`, 33 bytes). Comparing the X coordinate identifies the same
/// key in every form. Mirrors `publicKeyX` in `src/lib/utils/user.ts`.
fn public_key_x(key: &str) -> String {
    let value = key.trim().to_ascii_lowercase();
    let value = value.strip_prefix("0x").unwrap_or(&value);
    if value.len() == 130 && value.starts_with("04") {
        return value[2..66].to_string();
    }
    if value.len() == 66 && (value.starts_with("02") || value.starts_with("03")) {
        return value[2..66].to_string();
    }
    value.to_string()
}

/// Whether two keys belong to the same identity, in any of the forms above.
fn same_public_key(a: &str, b: &str) -> bool {
    let x = public_key_x(a);
    !x.is_empty() && x == public_key_x(b)
}

/// Normalises one status-go chat record into a channel.
///
/// Deprecated chat types (`Profile`, `Timeline`) and records without an id are
/// skipped. A direct chat carries the peer key as its only member; status-go
/// does not list channel members in the chat record, so a group starts empty.
pub fn channel_from_chat(chat: &Value) -> Option<Channel> {
    let id = chat
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if id.is_empty() {
        return None;
    }
    let chat_type = chat.get("chatType").and_then(Value::as_u64).unwrap_or(0);
    let kind = match chat_type {
        1 => ChannelKind::Direct,
        // Public channel, private group and community channel are all groups in
        // the domain model: a channel is a Logos group.
        2 | 3 | 6 => ChannelKind::Group,
        _ => return None,
    };
    let active = chat.get("active").and_then(Value::as_bool).unwrap_or(true);
    let muted = chat.get("muted").and_then(Value::as_bool).unwrap_or(false);
    let can_post = chat.get("canPost").and_then(Value::as_bool).unwrap_or(true);
    let unread_count = chat
        .get("unviewedMessagesCount")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u32::MAX as u64) as u32;
    let community_id = chat
        .get("communityId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_string);
    let members = if kind == ChannelKind::Direct {
        vec![id.clone()]
    } else {
        Vec::new()
    };
    Some(Channel {
        id,
        backend: ChatBackend::Status,
        kind,
        title: chat
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        description: chat
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        members,
        // Status persists every chat, so a record it returns is live while the
        // chat is active and posting is allowed; history-only is a Logos concept.
        live: active && can_post,
        history_only: false,
        active,
        muted,
        unread_count,
        community_id,
    })
}

/// Normalises one status-go message into the domain model.
///
/// `own_key` is the profile's public key from settings; a message is the user's
/// own when status-go marks it outgoing (`outgoingStatus`), when its sender is
/// `"me"`, or when the sender key is the profile key in any form. `delivered`
/// means the outgoing status reached `delivered`.
pub fn message_from_raw(raw: &Value, channel_id: &str, own_key: &str) -> Option<Message> {
    let id = raw
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if id.is_empty() {
        return None;
    }
    let sender = raw
        .get("from")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let outgoing = raw
        .get("outgoingStatus")
        .and_then(Value::as_str)
        .unwrap_or("");
    let from_self = sender == "me" || !outgoing.is_empty() || same_public_key(&sender, own_key);
    let channel = raw
        .get("chatId")
        .and_then(Value::as_str)
        .filter(|c| !c.is_empty())
        .unwrap_or(channel_id)
        .to_string();
    Some(Message {
        id,
        channel_id: channel,
        sender,
        content: raw
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        timestamp_ms: raw.get("timestamp").and_then(Value::as_u64).unwrap_or(0),
        delivered: outgoing == "delivered",
        from_self,
        edited: raw.get("editedAt").and_then(Value::as_u64).unwrap_or(0) > 0,
    })
}

/// Public key of the signed-in profile, or an empty string when it cannot be read.
async fn own_public_key() -> String {
    call("settings_getSettings", json!([]))
        .await
        .ok()
        .and_then(|settings| {
            settings
                .get("public-key")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default()
}

/// Reads the chats of the signed-in profile and normalises them.
///
/// # Errors
/// `Backend` when the messenger is not running or refuses the request.
pub async fn list_channels() -> AppResult<Vec<Channel>> {
    let chats = call("wakuext_chats", json!([])).await?;
    let list = chats
        .as_array()
        .ok_or_else(|| AppError::backend("status-go returned no chat list"))?;
    Ok(list.iter().filter_map(channel_from_chat).collect())
}

/// Reads one page of a channel's history and normalises it.
///
/// # Errors
/// `Backend` when the messenger is not running or refuses the request.
pub async fn messages(channel_id: &str, limit: u32, cursor: &str) -> AppResult<MessagesPage> {
    let own_key = own_public_key().await;
    let res = call("wakuext_chatMessages", json!([channel_id, cursor, limit])).await?;
    let raw = res
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let messages = raw
        .iter()
        .filter_map(|m| message_from_raw(m, channel_id, &own_key))
        .collect();
    let next = res
        .get("cursor")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok(MessagesPage {
        messages,
        cursor: next,
    })
}

// ===========================================================================
// WRITES
// ===========================================================================

fn hex_bytes(value: &str) -> Option<Vec<u8>> {
    let clean = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))?;
    if clean.is_empty()
        || !clean.len().is_multiple_of(2)
        || !clean.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).ok())
        .collect()
}

fn is_base58_multibase(value: &str) -> bool {
    value.strip_prefix('z').is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| matches!(b, b'1'..=b'9' | b'A'..=b'H' | b'J'..=b'N' | b'P'..=b'Z' | b'a'..=b'k' | b'm'..=b'z'))
    })
}

/// Converts a Status public key to the multibase base58btc form (`zQ3…`) that
/// `wakuext_sendContactRequest` expects.
///
/// Accepts a key that is already multibase, a compressed key (`0x02`/`0x03` +
/// 32 bytes) and an uncompressed one (`0x04` + 32 + 32 bytes; compressed here by
/// the parity of Y). status-go decodes plain `0x`-hex as `f` + hex and refuses it
/// with `unsupported public key type`.
///
/// # Errors
/// `Config` when the value is not a public key in any of the forms above.
pub fn key_to_multibase(key: &str) -> AppResult<String> {
    let value = key.trim();
    if is_base58_multibase(value) {
        return Ok(value.to_string());
    }
    let bytes = hex_bytes(value)
        .ok_or_else(|| AppError::config("unsupported Status key: expected a public key"))?;
    let compressed: [u8; 33] = match bytes.len() {
        33 if bytes[0] == 0x02 || bytes[0] == 0x03 => bytes.try_into().unwrap_or([0; 33]),
        65 if bytes[0] == 0x04 => {
            let mut out = [0u8; 33];
            out[0] = if bytes[64] % 2 == 0 { 0x02 } else { 0x03 };
            out[1..].copy_from_slice(&bytes[1..33]);
            out
        }
        _ => {
            return Err(AppError::config(
                "unsupported Status key: expected a public key",
            ));
        }
    };
    let mut payload = Vec::with_capacity(35);
    payload.extend_from_slice(&SECP256K1_PUB_PREFIX);
    payload.extend_from_slice(&compressed);
    Ok(format!("z{}", bs58::encode(payload).into_string()))
}

/// Creates a direct chat with a Status contact: sends a contact request and
/// returns the chat when status-go has already listed it, otherwise a channel
/// that is not live yet (the chat opens once the contact accepts).
///
/// # Errors
/// `Config` for an empty or malformed key; `Backend` when the messenger is not
/// running or refuses the request.
pub async fn create_direct(peer: &str) -> AppResult<Channel> {
    let peer = peer.trim();
    if peer.is_empty() {
        return Err(AppError::config("peer key is required"));
    }
    let id = key_to_multibase(peer)?;
    call(
        "wakuext_sendContactRequest",
        json!([{ "id": id, "message": CONTACT_REQUEST_TEXT }]),
    )
    .await?;
    let channels = list_channels().await.unwrap_or_default();
    Ok(find_direct(&channels, peer).unwrap_or_else(|| Channel {
        id: peer.to_string(),
        backend: ChatBackend::Status,
        kind: ChannelKind::Direct,
        title: String::new(),
        description: String::new(),
        members: vec![peer.to_string()],
        live: false,
        history_only: false,
        active: false,
        muted: false,
        unread_count: 0,
        community_id: None,
    }))
}

fn find_direct(channels: &[Channel], peer: &str) -> Option<Channel> {
    channels
        .iter()
        .find(|c| {
            c.backend == ChatBackend::Status
                && c.kind == ChannelKind::Direct
                && (c.id == peer || same_public_key(&c.id, peer))
        })
        .cloned()
}

/// Body of `wakuext_sendChatMessage` for a text message or a comment.
fn send_message_params(
    channel_id: &str,
    text: &str,
    community_id: &str,
    response_to: &str,
) -> Value {
    json!([{
        "id": "",
        "chatId": channel_id,
        "text": text,
        "contentType": 1,
        "communityId": community_id,
        "responseTo": response_to,
    }])
}

/// Picks the sent message out of a `wakuext_sendChatMessage` answer.
///
/// The answer carries the new message and, for a comment, its parent: the sent
/// one is the message with the same text whose `responseTo` matches the request.
fn sent_message(
    res: &Value,
    channel_id: &str,
    text: &str,
    response_to: &str,
    own_key: &str,
) -> Option<Message> {
    let raw = res.get("messages").and_then(Value::as_array)?;
    let matching = |m: &&Value| {
        m.get("text").and_then(Value::as_str) == Some(text)
            && m.get("responseTo").and_then(Value::as_str).unwrap_or("") == response_to
    };
    let sent = raw.iter().find(matching).or_else(|| {
        raw.iter().find(|m| {
            m.get("text").and_then(Value::as_str) == Some(text)
                && m.get("responseTo")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .is_empty()
        })
    })?;
    message_from_raw(sent, channel_id, own_key)
}

/// Sends a text message (or a comment with `response_to`) to a Status channel
/// and returns the sent message as the domain model.
///
/// # Errors
/// `Config` for an empty text; `Backend` when the messenger is not running or
/// refuses the send.
pub async fn send_message(
    channel_id: &str,
    text: &str,
    community_id: &str,
    response_to: &str,
) -> AppResult<Message> {
    if text.trim().is_empty() {
        return Err(AppError::config("message text is required"));
    }
    let own_key = own_public_key().await;
    let res = call(
        "wakuext_sendChatMessage",
        send_message_params(channel_id, text, community_id, response_to),
    )
    .await?;
    Ok(
        sent_message(&res, channel_id, text, response_to, &own_key).unwrap_or_else(|| Message {
            id: String::new(),
            channel_id: channel_id.to_string(),
            sender: own_key,
            content: text.to_string(),
            timestamp_ms: now_ms().max(0) as u64,
            delivered: false,
            from_self: true,
            edited: false,
        }),
    )
}

/// Message id in the `0x`-hex form the edit call expects (`requests.EditMessage.id`
/// is `HexBytes`). Mirrors `normalizeHex` in `src/lib/status/messaging.ts`.
fn normalize_message_id(id: &str) -> String {
    let value = id.trim();
    if value.starts_with("0x") || value.starts_with("0X") {
        value.to_string()
    } else {
        format!("0x{value}")
    }
}

/// Body of `wakuext_editMessage`.
fn edit_message_params(message_id: &str, text: &str) -> Value {
    json!([{ "id": normalize_message_id(message_id), "text": text }])
}

/// Picks the edited message out of a `wakuext_editMessage` answer.
///
/// The answer carries the edited message (and its parent for a comment); the
/// message is found by its id.
fn edited_message(
    res: &Value,
    channel_id: &str,
    message_id: &str,
    own_key: &str,
) -> Option<Message> {
    let wanted = normalize_message_id(message_id);
    let raw = res.get("messages").and_then(Value::as_array)?;
    let found = raw.iter().find(|m| {
        m.get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| id.eq_ignore_ascii_case(&wanted))
    })?;
    message_from_raw(found, channel_id, own_key)
}

/// Replaces the text of an own Status message and returns the edited message
/// as the domain model.
///
/// # Errors
/// `Config` for an empty text; `Backend` when the messenger is not running or
/// refuses the edit.
pub async fn edit_message(channel_id: &str, message_id: &str, text: &str) -> AppResult<Message> {
    if text.trim().is_empty() {
        return Err(AppError::config("message text is required"));
    }
    let own_key = own_public_key().await;
    let res = call("wakuext_editMessage", edit_message_params(message_id, text)).await?;
    Ok(
        edited_message(&res, channel_id, message_id, &own_key).unwrap_or_else(|| Message {
            id: normalize_message_id(message_id),
            channel_id: channel_id.to_string(),
            sender: own_key,
            content: text.to_string(),
            timestamp_ms: 0,
            delivered: false,
            from_self: true,
            edited: true,
        }),
    )
}

/// Deletes a Status message for everyone or hides it on this profile's devices
/// only.
///
/// # Errors
/// `Backend` when the messenger is not running or refuses the deletion.
pub async fn delete_message(
    channel_id: &str,
    message_id: &str,
    for_everyone: bool,
) -> AppResult<()> {
    let message_id = message_id.trim();
    if for_everyone {
        call("wakuext_deleteMessageAndSend", json!([message_id])).await?;
    } else {
        call(
            "wakuext_deleteMessageForMeAndSync",
            json!([channel_id, message_id]),
        )
        .await?;
    }
    Ok(())
}

/// Channel kinds of the AKK scheme, with their description prefix and whether
/// joining needs approval (`src/lib/status/channelKind.ts`).
fn kind_settings(kind: &str) -> Option<(&'static str, bool)> {
    match kind {
        "news" => Some(("[news]", false)),
        "request" => Some(("[request]", true)),
        "issues" => Some(("[issues]", true)),
        _ => None,
    }
}

/// Body of `wakuext_createCommunity`: one community that holds the single
/// `general` channel status-go creates with it.
fn create_community_params(name: &str, description: &str, kind: &str) -> AppResult<Value> {
    let (prefix, joins_by_request) = kind_settings(kind).ok_or_else(|| {
        AppError::config("unknown channel kind: expected news, request or issues")
    })?;
    let name = name.trim();
    let description = description.trim();
    if name.is_empty() {
        return Err(AppError::config("name is required"));
    }
    if name.len() > CHANNEL_NAME_MAX {
        return Err(AppError::config(format!(
            "Name is longer than {CHANNEL_NAME_MAX} bytes"
        )));
    }
    if description.is_empty() {
        return Err(AppError::config("description is required"));
    }
    if description.len() > CHANNEL_DESCRIPTION_MAX {
        return Err(AppError::config(format!(
            "Description is longer than {CHANNEL_DESCRIPTION_MAX} bytes"
        )));
    }
    // `CommunityAccessValue`: 1 = auto accept, 3 = manual accept.
    let membership = if joins_by_request { 3 } else { 1 };
    Ok(json!([{
        "name": name,
        "description": format!("{prefix} {description}").trim(),
        "color": "#4360DF",
        "emoji": "",
        "membership": membership,
        "ensOnly": false,
        "image": "",
        "imageAx": 0,
        "imageAy": 0,
        "imageBx": 0,
        "imageBy": 0,
        "banner": { "imagePath": "", "x": 0, "y": 0, "width": 0, "height": 0 },
    }]))
}

/// Creates a Status channel (the AKK scheme: a community holding a single
/// `general` channel) and returns it as a domain channel.
///
/// # Errors
/// `Config` for an empty or overlong name/description or an unknown kind;
/// `Backend` when the messenger is not running or refuses the creation.
pub async fn create_channel(name: &str, description: &str, kind: &str) -> AppResult<Channel> {
    let params = create_community_params(name, description, kind)?;
    let res = call("wakuext_createCommunity", params).await?;
    let community_id = res
        .get("communities")
        .and_then(Value::as_array)
        .and_then(|list| list.first())
        .and_then(|c| c.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::backend("createCommunity returned no community"))?;
    let chat_id = res
        .get("chats")
        .and_then(Value::as_array)
        .and_then(|list| list.first())
        .and_then(|c| c.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::backend("createCommunity returned no channel"))?;
    Ok(Channel {
        id: chat_id.to_string(),
        backend: ChatBackend::Status,
        kind: ChannelKind::Group,
        title: name.trim().to_string(),
        description: description.trim().to_string(),
        members: Vec::new(),
        live: true,
        history_only: false,
        active: true,
        muted: false,
        unread_count: 0,
        community_id: Some(community_id.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own_uncompressed() -> String {
        // 0x04 + X (32 bytes) + Y (32 bytes): 65 bytes, the form settings carry.
        format!("0x04{}{}", "aa".repeat(32), "bb".repeat(32))
    }

    fn own_compressed() -> String {
        // 0x03 + X: 33 bytes, the form a channel message's `from` has.
        format!("0x03{}", "aa".repeat(32))
    }

    fn other_key() -> String {
        format!("0x02{}", "cc".repeat(32))
    }

    #[test]
    fn a_key_is_compared_by_its_x_coordinate_in_both_forms() {
        let own_uncompressed = own_uncompressed();
        let own_compressed = own_compressed();
        let other = other_key();
        assert_eq!(own_uncompressed.len(), 132);
        assert_eq!(own_compressed.len(), 68);
        assert_eq!(
            public_key_x(&own_uncompressed),
            public_key_x(&own_compressed)
        );
        assert!(same_public_key(&own_uncompressed, &own_compressed));
        assert!(same_public_key(&own_compressed, &own_uncompressed));
        assert!(!same_public_key(&other, &own_uncompressed));
        assert!(!same_public_key("", &own_uncompressed));
        assert!(!same_public_key("me", &own_uncompressed));
    }

    #[test]
    fn chats_become_direct_and_group_channels() {
        let own = own_uncompressed();
        let direct = json!({
            "id": own,
            "name": "Alice",
            "chatType": 1,
            "active": true,
            "unviewedMessagesCount": 3,
            "canPost": true,
        });
        let channel = channel_from_chat(&direct).unwrap();
        assert_eq!(channel.kind, ChannelKind::Direct);
        assert_eq!(channel.backend, ChatBackend::Status);
        assert_eq!(channel.title, "Alice");
        assert_eq!(channel.members, vec![own]);
        assert!(channel.live && channel.active && !channel.history_only);
        assert_eq!(channel.unread_count, 3);
        assert_eq!(channel.community_id, None);

        let community_channel = json!({
            "id": "0xcomm0xchan",
            "name": "general",
            "description": "General talk",
            "chatType": 6,
            "communityId": "0xcomm",
            "active": true,
            "muted": true,
        });
        let channel = channel_from_chat(&community_channel).unwrap();
        assert_eq!(channel.kind, ChannelKind::Group);
        assert_eq!(channel.description, "General talk");
        assert!(channel.muted);
        assert!(channel.members.is_empty());
        assert_eq!(channel.community_id.as_deref(), Some("0xcomm"));

        // A public channel is a group too in the domain model.
        assert_eq!(
            channel_from_chat(&json!({"id": "0xpub", "name": "news", "chatType": 2}))
                .unwrap()
                .kind,
            ChannelKind::Group
        );
    }

    #[test]
    fn deactivated_and_unpostable_chats_are_not_live() {
        let deactivated = channel_from_chat(&json!({
            "id": "0x1", "name": "old", "chatType": 1, "active": false,
        }))
        .unwrap();
        assert!(!deactivated.active);
        assert!(!deactivated.live);
        assert!(
            !deactivated.history_only,
            "Status has no history-only chats"
        );

        let read_only = channel_from_chat(&json!({
            "id": "0x2", "name": "gated", "chatType": 6, "communityId": "0xcomm", "canPost": false,
        }))
        .unwrap();
        assert!(read_only.active);
        assert!(!read_only.live, "posting is not allowed");
    }

    #[test]
    fn deprecated_chat_types_and_empty_ids_are_skipped() {
        assert!(channel_from_chat(&json!({"id": "p", "chatType": 4})).is_none());
        assert!(channel_from_chat(&json!({"id": "t", "chatType": 5})).is_none());
        assert!(channel_from_chat(&json!({"id": "", "chatType": 1})).is_none());
        assert!(channel_from_chat(&json!({"chatType": 1})).is_none());
    }

    #[test]
    fn messages_carry_sender_delivery_and_own_flag() {
        let own_uncompressed = own_uncompressed();
        let own_compressed = own_compressed();
        let other = other_key();

        let incoming = json!({
            "id": "m1",
            "chatId": "c1",
            "from": other,
            "text": "hello",
            "timestamp": 1700000000000u64,
        });
        let message = message_from_raw(&incoming, "c1", &own_uncompressed).unwrap();
        assert_eq!(message.sender, other);
        assert_eq!(message.content, "hello");
        assert_eq!(message.timestamp_ms, 1_700_000_000_000);
        assert!(!message.from_self);
        assert!(!message.delivered);

        // Own message: the compressed sender key matches the uncompressed profile key.
        let own = json!({
            "id": "m2",
            "chatId": "c1",
            "from": own_compressed,
            "text": "hi",
            "timestamp": 5,
            "outgoingStatus": "delivered",
        });
        let message = message_from_raw(&own, "c1", &own_uncompressed).unwrap();
        assert!(message.from_self);
        assert!(message.delivered);

        // Outgoing status alone is enough, and "sent" is not delivered yet.
        let sending = json!({
            "id": "m3", "from": "someone", "text": "?", "outgoingStatus": "sent",
        });
        let message = message_from_raw(&sending, "channel-arg", &own_uncompressed).unwrap();
        assert!(message.from_self);
        assert!(!message.delivered);
        assert_eq!(
            message.channel_id, "channel-arg",
            "chatId falls back to the argument"
        );

        // A local echo without a key; and a message without an id is skipped.
        let echo = json!({"id": "m4", "from": "me", "text": "echo"});
        assert!(message_from_raw(&echo, "c1", "").unwrap().from_self);
        assert!(message_from_raw(&json!({"text": "no id"}), "c1", "").is_none());

        // editedAt is a Lamport clock: non-zero means the text was replaced.
        let edited = json!({"id": "m5", "from": "me", "text": "fixed", "editedAt": 7});
        assert!(message_from_raw(&edited, "c1", "").unwrap().edited);
        assert!(!message_from_raw(&echo, "c1", "").unwrap().edited);
        let zero = json!({"id": "m6", "from": "me", "text": "x", "editedAt": 0});
        assert!(!message_from_raw(&zero, "c1", "").unwrap().edited);
    }

    #[test]
    fn status_keys_become_multibase_like_status_go_expects() {
        // The real sample from src/lib/status/invite.test.ts.
        let hex = "0x03ddf4c625afcbf7fb9fe189e43b9158b70e8f01fe968e41ae49f258aa9b7d1400";
        let expected = "zQ3shuaXi1bQ6iVowkgm6eUtt5PPToUUpifePDvereeupioks";
        assert_eq!(key_to_multibase(hex).unwrap(), expected);
        // Already multibase: passed through unchanged.
        assert_eq!(key_to_multibase(expected).unwrap(), expected);
        // The uncompressed form is compressed by the parity of Y: an even Y
        // gives the 0x02 prefix of the same key as the compressed sample.
        let even_y = format!("0x04{}{}", "aa".repeat(32), "cc".repeat(32));
        let compressed_even = format!("0x02{}", "aa".repeat(32));
        assert_eq!(
            key_to_multibase(&even_y).unwrap(),
            key_to_multibase(&compressed_even).unwrap()
        );
        let odd_y = format!("0x04{}{}ff", "aa".repeat(32), "bb".repeat(31));
        let compressed_odd = format!("0x03{}", "aa".repeat(32));
        assert_eq!(
            key_to_multibase(&odd_y).unwrap(),
            key_to_multibase(&compressed_odd).unwrap()
        );
        assert_ne!(
            key_to_multibase(&even_y).unwrap(),
            key_to_multibase(&odd_y).unwrap()
        );
        // Not a key at all.
        assert!(key_to_multibase("").is_err());
        assert!(key_to_multibase("z").is_err());
        assert!(key_to_multibase("z0OIl").is_err());
        assert!(key_to_multibase("0x1234").is_err());
        assert!(key_to_multibase("0x04deadbeef").is_err());
    }

    #[test]
    fn sending_picks_the_sent_message_from_the_answer() {
        let own = own_compressed();
        let answer = json!({
            "messages": [
                { "id": "parent", "chatId": "c1", "from": "other", "text": "post", "responseTo": "" },
                { "id": "sent", "chatId": "c1", "from": own, "text": "comment", "responseTo": "parent", "outgoingStatus": "sent" },
            ]
        });
        let message = sent_message(&answer, "c1", "comment", "parent", &own).unwrap();
        assert_eq!(message.id, "sent");
        assert_eq!(message.content, "comment");
        assert!(message.from_self);
        assert!(!message.delivered);

        // A plain message: the same text without a parent is the sent one.
        let plain = json!({
            "messages": [
                { "id": "sent", "chatId": "c1", "from": own, "text": "hello", "responseTo": "" },
                { "id": "other", "chatId": "c1", "from": "other", "text": "hello", "responseTo": "x" },
            ]
        });
        assert_eq!(
            sent_message(&plain, "c1", "hello", "", &own).unwrap().id,
            "sent"
        );
        // Nothing matches: no message (the caller falls back to a local echo).
        assert!(sent_message(&json!({"messages": []}), "c1", "hello", "", &own).is_none());
        assert!(sent_message(&json!({}), "c1", "hello", "", &own).is_none());

        let params = send_message_params("c1", "hi", "0xcomm", "");
        assert_eq!(params[0]["chatId"], "c1");
        assert_eq!(params[0]["text"], "hi");
        assert_eq!(params[0]["contentType"], 1);
        assert_eq!(params[0]["communityId"], "0xcomm");
        assert_eq!(params[0]["responseTo"], "");
    }

    #[test]
    fn a_channel_request_carries_the_kind_prefix_and_membership() {
        let news = create_community_params("News", "Daily updates", "news").unwrap();
        assert_eq!(news[0]["name"], "News");
        assert_eq!(news[0]["description"], "[news] Daily updates");
        assert_eq!(news[0]["membership"], 1);

        let request = create_community_params("Bugs", "Report bugs", "request").unwrap();
        assert_eq!(request[0]["description"], "[request] Report bugs");
        assert_eq!(request[0]["membership"], 3);

        let issues = create_community_params("Issues", "Track issues", "issues").unwrap();
        assert_eq!(issues[0]["description"], "[issues] Track issues");
        assert_eq!(issues[0]["membership"], 3);

        // Validation: empty fields, overlong byte lengths, unknown kind.
        assert!(create_community_params("", "d", "news").is_err());
        assert!(create_community_params("n", "", "news").is_err());
        assert!(create_community_params("n", "d", "other").is_err());
        assert!(create_community_params(&"a".repeat(31), "d", "news").is_err());
        assert!(create_community_params("n", &"a".repeat(141), "news").is_err());
        // Cyrillic is two bytes per character.
        assert!(create_community_params(&"я".repeat(16), "d", "news").is_err());
        assert!(create_community_params(&"я".repeat(15), "d", "news").is_ok());
    }

    #[test]
    fn a_direct_chat_is_found_by_any_form_of_the_peer_key() {
        let peer_uncompressed = own_uncompressed();
        let peer_compressed = own_compressed();
        let channels = vec![
            Channel {
                id: "0xother".into(),
                backend: ChatBackend::Status,
                kind: ChannelKind::Group,
                title: "group".into(),
                description: String::new(),
                members: Vec::new(),
                live: true,
                history_only: false,
                active: true,
                muted: false,
                unread_count: 0,
                community_id: None,
            },
            Channel {
                id: peer_uncompressed.clone(),
                backend: ChatBackend::Status,
                kind: ChannelKind::Direct,
                title: "Peer".into(),
                description: String::new(),
                members: vec![peer_uncompressed.clone()],
                live: true,
                history_only: false,
                active: true,
                muted: false,
                unread_count: 0,
                community_id: None,
            },
        ];
        let found = find_direct(&channels, &peer_compressed).unwrap();
        assert_eq!(found.id, peer_uncompressed);
        assert_eq!(found.title, "Peer");
        assert!(find_direct(&channels, &other_key()).is_none());
        // A group with the same id is not a direct chat.
        assert!(find_direct(&channels, "0xother").is_none());
    }

    #[test]
    fn an_edit_request_normalises_the_message_id_and_keeps_the_text() {
        assert_eq!(normalize_message_id("0x01ab"), "0x01ab");
        assert_eq!(normalize_message_id("01ab"), "0x01ab");
        assert_eq!(normalize_message_id(" 0X01ab "), "0X01ab");
        let params = edit_message_params("01ab", "fixed text");
        assert_eq!(params[0]["id"], "0x01ab");
        assert_eq!(params[0]["text"], "fixed text");
    }

    #[test]
    fn editing_picks_the_message_by_id_from_the_answer() {
        let own = own_compressed();
        let answer = json!({
            "messages": [
                { "id": "0xparent", "chatId": "c1", "from": "other", "text": "post", "responseTo": "" },
                { "id": "0x02AB", "chatId": "c1", "from": own, "text": "fixed", "editedAt": 9, "outgoingStatus": "delivered" },
            ]
        });
        let message = edited_message(&answer, "c1", "02ab", &own).unwrap();
        assert_eq!(message.id, "0x02AB");
        assert_eq!(message.channel_id, "c1");
        assert_eq!(message.content, "fixed");
        assert!(message.edited);
        assert!(message.from_self);
        assert!(message.delivered);

        // Nothing matches: the caller falls back to a local echo.
        assert!(edited_message(&json!({"messages": []}), "c1", "02ab", &own).is_none());
        assert!(edited_message(&json!({}), "c1", "02ab", &own).is_none());
    }
}
