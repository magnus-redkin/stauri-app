//! Notes over the Logos transport: a private Logos group named "Notes".
//!
//! The Logos identity of a profile is its account, derived from the profile's
//! seed phrase (see `chat::logos::derive_account_seed`), so every device of the
//! profile has the same Logos address; each device holds an installation of its
//! own, endorsed by that account in the account log. The notes travel as the
//! same JSON records in a Logos group named [`GROUP_NAME`] whose description is
//! [`GROUP_MARKER`]. The group's only participant is the profile's own account,
//! and logos-chat adds every installation of an account to a group created with
//! it — so a second device of the profile joins the same group on its own, and
//! there is no address to enter and no synchronisation procedure.
//!
//! When two devices each create the group before seeing the other, both groups
//! carry the marker; the one with the smallest id is used for writing (the
//! choice is the same on every device) and every marked group is read, so the
//! records still merge by the usual rule.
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

/// The own Logos account address of the open client, if it is open.
pub fn own_account() -> Option<String> {
    crate::chat::logos::status().map(|info| info.address)
}

/// The notes group used for writing: among the live groups carrying the
/// marker, the one with the smallest id (the same choice on every device).
/// `None` when the client knows none — a group from a previous session is not
/// live after a restart and cannot be written to.
///
/// # Errors
/// `Backend` when the channel list cannot be read.
pub fn group_blocking() -> AppResult<Option<String>> {
    let channels = crate::chat::logos::list_channels_blocking()?;
    Ok(channels
        .into_iter()
        .filter(is_notes_channel)
        .map(|c| c.id)
        .min())
}

/// The notes group, created when there is none yet. When there is one, every
/// installation of the own account that is not in it yet is added: a device
/// endorsed after the group was created joins on its next pull.
///
/// # Errors
/// `Config` when the Logos client is closed; `Backend` when logos-chat refuses
/// the creation or the add.
pub fn ensure_group_blocking() -> AppResult<String> {
    let own = own_account().ok_or_else(|| AppError::config("logos: the client is not open"))?;
    if let Some(group) = group_blocking()? {
        match crate::chat::logos::add_accounts_to_group_blocking(group.clone(), vec![own]) {
            Ok(true) => {
                tracing::info!(channel = %group, "notes: own installations added to the group")
            }
            Ok(false) => {}
            Err(e) => tracing::warn!(error = %e.message, "notes: cannot add the own installations"),
        }
        return Ok(group);
    }
    let channel = crate::chat::logos::create_group_for_accounts_blocking(
        GROUP_NAME.to_string(),
        GROUP_MARKER.to_string(),
        vec![own],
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
    // Refresh the conversations into app.db first: a group the other device has
    // just invited this one to is known to the client before its row exists.
    let _ = crate::chat::logos::list_channels_blocking();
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
    fn without_an_open_client_there_is_no_own_account() {
        assert!(own_account().is_none());
    }
}
