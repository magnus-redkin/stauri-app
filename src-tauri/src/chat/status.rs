//! The Status adapter of Messaging: status-go chats and messages normalised into
//! the domain model of [`crate::chat`].
//!
//! Only reads here: the existing status-go calls of the chat UI keep doing their
//! writes until the UI moves onto the model. Normalisation is pure functions so
//! the mapping is covered by unit tests without a running backend.

use std::time::Duration;

use serde_json::{Value, json};

use crate::chat::{Channel, ChannelKind, ChatBackend, Message, MessagesPage};
use crate::core::backend::Backend;
use crate::core::error::{AppError, AppResult};

/// Timeout of one status-go RPC call made by the adapter. Without it a hung call
/// would hold the channel list forever.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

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
    }
}
