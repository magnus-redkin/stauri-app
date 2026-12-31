//! Notes over the Logos transport: a private Logos group named "Notes".
//!
//! Logos identity is per installation: `logos-chat` creates a random account and
//! installation in each `chat.db` (`IdentityMode::LoadOrCreate`) and has no way
//! to import an identity from the profile seed. Two devices of one Stauri
//! profile therefore have two Logos addresses, and a content topic derived from
//! the profile key — the Status transport — is not possible here. The notes
//! travel instead as the same JSON records in a Logos group named [`GROUP_NAME`]
//! whose description is [`GROUP_MARKER`]. The first device creates the group;
//! another device is added to it once by its Logos address, and from then on
//! reads and writes the same group with no sync procedure.
//!
//! The group is a transport, not a conversation: [`crate::chat::messaging_channels`]
//! hides it from the chat list. `libchat` in the pinned revision does not
//! persist a created GroupV3 across restarts; the records stay in `app.db`, so
//! reading keeps working, and a send the client can no longer address falls
//! back to the Status transport in [`super::notes_sync`].

use crate::chat::{Channel, ChannelKind, ChatBackend};
use crate::core::error::{AppError, AppResult};
use crate::notes::NoteRecord;

/// Name of the Logos group that carries the notes.
pub const GROUP_NAME: &str = "Notes";
/// Description marking the group as the notes transport (group metadata cannot
/// be changed after creation).
pub const GROUP_MARKER: &str = "stauri-notes:v1";

/// Whether `channel` is a Logos notes group.
pub fn is_notes_channel(channel: &Channel) -> bool {
    channel.backend == ChatBackend::Logos
        && channel.kind == ChannelKind::Group
        && channel.description == GROUP_MARKER
}

/// Whether the Logos transport can be used: the embedded client is open.
pub fn available() -> bool {
    crate::chat::logos::status().is_some()
}

/// The notes group of this installation: the live group when the client knows
/// one, otherwise the conversation `app.db` remembers with the marker.
///
/// # Errors
/// `Backend`/`Io` when the channel list cannot be read.
pub fn group_blocking() -> AppResult<Option<String>> {
    let channels = crate::chat::logos::list_channels_blocking()?;
    if let Some(id) = channels.into_iter().find(is_notes_channel).map(|c| c.id) {
        return Ok(Some(id));
    }
    // A created GroupV3 is not persisted by libchat across a restart; the row in
    // app.db still names the group (a send to it fails and falls back to the
    // Status transport until libchat persists conversations).
    Ok(
        crate::chat::logos::stored_conversations_blocking(GROUP_MARKER)?
            .into_iter()
            .find(|c| c.class == "group")
            .map(|c| c.convo_id),
    )
}

/// The notes group, created when there is none yet.
///
/// # Errors
/// `Config` when the Logos client is closed; `Backend` when logos-chat refuses
/// the creation.
pub fn ensure_group_blocking() -> AppResult<String> {
    if let Some(id) = group_blocking()? {
        return Ok(id);
    }
    let channel = crate::chat::logos::create_group_blocking(
        GROUP_NAME.to_string(),
        GROUP_MARKER.to_string(),
    )?;
    tracing::info!(channel = %channel.id, "notes: logos group created");
    Ok(channel.id)
}

/// Sends one record to the notes group.
///
/// # Errors
/// `Config` for an empty or overlong record text or a closed client; `Backend`
/// when logos-chat refuses the send.
fn send_record_blocking(group: &str, record: &NoteRecord) -> AppResult<()> {
    let text = serde_json::to_string(record)
        .map_err(|e| AppError::internal(format!("notes: record: {e}")))?;
    crate::chat::logos::send_message_blocking(group.to_string(), text).map(|_| ())
}

/// Sends records to the notes group, oldest first. Returns the records the
/// group accepted and the first error, if any.
pub fn send_records_blocking(records: &[NoteRecord]) -> (Vec<NoteRecord>, Option<AppError>) {
    let group = match ensure_group_blocking() {
        Ok(group) => group,
        Err(e) => return (Vec::new(), Some(e)),
    };
    let epoch = crate::session::epoch();
    let mut sent = Vec::new();
    for record in records {
        if crate::session::epoch() != epoch {
            return (
                sent,
                Some(AppError::config("notes: session changed during flush")),
            );
        }
        match send_record_blocking(&group, record) {
            Ok(()) => sent.push(record.clone()),
            Err(e) => return (sent, Some(e)),
        }
    }
    (sent, None)
}

/// Records found in the stored messages of every Logos notes group.
///
/// # Errors
/// `Io` when `app.db` cannot be read.
pub fn records_blocking() -> AppResult<Vec<NoteRecord>> {
    let mut records = Vec::new();
    for convo in crate::chat::logos::stored_conversations_blocking(GROUP_MARKER)? {
        for message in crate::chat::logos::all_messages_blocking(&convo.convo_id)? {
            if let Ok(record) = crate::notes::parse_record(&message.content) {
                records.push(record);
            }
        }
    }
    Ok(records)
}

/// Adds another device's Logos address to the notes group, creating the group
/// first when this is the first device.
///
/// # Errors
/// `Config` for an address that is not a Logos address or a closed client;
/// `Backend` when logos-chat refuses the add.
pub fn add_device_blocking(address: String) -> AppResult<()> {
    let address = address.trim().to_string();
    if !crate::chat::is_logos_address(&address) {
        return Err(AppError::config(
            "notes: a Logos address is 64 hex characters",
        ));
    }
    let group = ensure_group_blocking()?;
    let members = crate::chat::logos::group_members_blocking(&group)?;
    if members.iter().any(|m| m.eq_ignore_ascii_case(&address)) {
        return Ok(());
    }
    crate::chat::logos::add_members_blocking(group, vec![address])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(backend: ChatBackend, kind: ChannelKind, description: &str) -> Channel {
        Channel {
            id: "c1".into(),
            backend,
            kind,
            title: GROUP_NAME.into(),
            description: description.into(),
            members: Vec::new(),
            live: true,
            history_only: false,
            active: true,
            muted: false,
            unread_count: 0,
            community_id: None,
        }
    }

    #[test]
    fn only_a_logos_group_with_the_marker_is_the_notes_transport() {
        assert!(is_notes_channel(&channel(
            ChatBackend::Logos,
            ChannelKind::Group,
            GROUP_MARKER
        )));
        assert!(!is_notes_channel(&channel(
            ChatBackend::Logos,
            ChannelKind::Direct,
            GROUP_MARKER
        )));
        assert!(!is_notes_channel(&channel(
            ChatBackend::Status,
            ChannelKind::Group,
            GROUP_MARKER
        )));
        assert!(!is_notes_channel(&channel(
            ChatBackend::Logos,
            ChannelKind::Group,
            "other"
        )));
        assert!(!is_notes_channel(&channel(
            ChatBackend::Logos,
            ChannelKind::Group,
            ""
        )));
    }

    #[test]
    fn without_an_open_client_there_is_no_logos_transport() {
        // No Logos client is opened in unit tests: nothing is available and no
        // group is found.
        assert!(!available());
        assert!(group_blocking().unwrap().is_none());
        assert!(records_blocking().unwrap().is_empty());
    }

    #[test]
    fn adding_a_device_requires_a_logos_address() {
        assert!(add_device_blocking("not-an-address".to_string()).is_err());
        assert!(add_device_blocking("0x".to_string()).is_err());
        assert!(add_device_blocking("ab".repeat(31)).is_err());
        // A valid address needs an open client; without one it is a Config error.
        assert!(add_device_blocking("ab".repeat(32)).is_err());
    }
}
