//! Snapshots of a profile directory around a destructive reset.
//!
//! `resetLocalProfileAndRestore` deletes the local copy of a locked profile and
//! then creates a new one from the seed phrase. The deletion comes first because
//! status-go refuses a restore over an existing profile (`keypair already
//! added`), so the old folder is copied aside beforehand and put back if the
//! restore fails; the snapshot is removed once the outcome is known.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::appdirs;
use crate::core::error::{AppError, AppResult};

/// Data directory of the active network, as status-go's root data dir uses it.
fn network_data_dir() -> AppResult<PathBuf> {
    let base =
        appdirs::data_dir().ok_or_else(|| AppError::config("no application data directory"))?;
    let network = crate::session::network().ok_or_else(|| AppError::config("no active network"))?;
    Ok(base.join(network))
}

/// A name that can be a single path component: the key uid goes into paths.
fn checked_component(value: &str) -> AppResult<&str> {
    let v = value.trim();
    let ok = !v.is_empty()
        && v != "."
        && v != ".."
        && v.len() <= 128
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(v)
    } else {
        Err(AppError::config(format!("profile: invalid name {value:?}")))
    }
}

fn profile_dir(data_root: &Path, key_uid: &str) -> AppResult<PathBuf> {
    Ok(data_root.join("keystore").join(checked_component(key_uid)?))
}

fn backups_root(data_root: &Path) -> PathBuf {
    data_root.join("profile-backups")
}

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// Copies the profile folder of `key_uid` into the backup directory.
///
/// Returns the snapshot path, or an empty string when there is no folder to
/// copy (nothing was ever stored for that profile here).
fn backup_profile(data_root: &Path, key_uid: &str) -> AppResult<String> {
    let key = checked_component(key_uid)?;
    let src = profile_dir(data_root, key_uid)?;
    if !src.is_dir() {
        return Ok(String::new());
    }
    let root = backups_root(data_root);
    std::fs::create_dir_all(&root).map_err(|e| AppError::io(format!("{}: {e}", root.display())))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let dst = root.join(format!("{key}-{nanos}-{}", std::process::id()));
    copy_dir_all(&src, &dst).map_err(|e| AppError::io(format!("profile backup: {e}")))?;
    Ok(dst.to_string_lossy().into_owned())
}

/// Resolves a snapshot path and refuses anything outside the backup directory.
fn checked_backup(data_root: &Path, backup: &str) -> AppResult<PathBuf> {
    let root = backups_root(data_root);
    let root_canon = root
        .canonicalize()
        .map_err(|e| AppError::io(format!("{}: {e}", root.display())))?;
    let path = PathBuf::from(backup)
        .canonicalize()
        .map_err(|e| AppError::io(format!("profile backup: {e}")))?;
    if path == root_canon || !path.starts_with(&root_canon) {
        return Err(AppError::config(
            "profile backup: path is outside the backup directory",
        ));
    }
    Ok(path)
}

/// Puts a snapshot back as the profile folder, replacing whatever a failed
/// restore left behind.
fn restore_profile_backup(data_root: &Path, key_uid: &str, backup: &str) -> AppResult<()> {
    let backup = checked_backup(data_root, backup)?;
    let target = profile_dir(data_root, key_uid)?;
    if target.exists() {
        std::fs::remove_dir_all(&target)
            .map_err(|e| AppError::io(format!("{}: {e}", target.display())))?;
    }
    if std::fs::rename(&backup, &target).is_err() {
        copy_dir_all(&backup, &target)
            .map_err(|e| AppError::io(format!("profile restore: {e}")))?;
        std::fs::remove_dir_all(&backup)
            .map_err(|e| AppError::io(format!("{}: {e}", backup.display())))?;
    }
    Ok(())
}

fn discard_profile_backup(data_root: &Path, backup: &str) -> AppResult<()> {
    let backup = checked_backup(data_root, backup)?;
    std::fs::remove_dir_all(&backup).map_err(|e| AppError::io(format!("{}: {e}", backup.display())))
}

/// Snapshots the profile folder before a reset. Empty string: nothing to copy.
///
/// # Errors
/// `Config` for an invalid key uid or no active network; `Io` when the copy fails.
#[tauri::command]
pub fn profile_backup(key_uid: String) -> AppResult<String> {
    let data_root = network_data_dir()?;
    let backup = backup_profile(&data_root, &key_uid)?;
    if !backup.is_empty() {
        tracing::info!(key = %key_uid, backup = %backup, "profile folder backed up before reset");
    }
    Ok(backup)
}

/// Puts a snapshot back as the profile folder after a failed restore.
///
/// # Errors
/// `Config` for a path outside the backup directory; `Io` on a failed move.
#[tauri::command]
pub fn profile_restore_backup(key_uid: String, backup: String) -> AppResult<()> {
    let data_root = network_data_dir()?;
    restore_profile_backup(&data_root, &key_uid, &backup)?;
    tracing::info!(key = %key_uid, "profile folder restored from backup");
    Ok(())
}

/// Removes a snapshot once the reset has succeeded or failed for good.
///
/// # Errors
/// `Config` for a path outside the backup directory; `Io` on a failed removal.
#[tauri::command]
pub fn profile_discard_backup(backup: String) -> AppResult<()> {
    let data_root = network_data_dir()?;
    discard_profile_backup(&data_root, &backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_is_put_back_and_removed() {
        let root = std::env::temp_dir().join(format!(
            "stauri-profile-backup-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let profile = root.join("keystore").join("0xabc");
        std::fs::create_dir_all(profile.join("db")).unwrap();
        std::fs::write(profile.join("db").join("messages"), b"old").unwrap();
        std::fs::write(profile.join("key"), b"secret").unwrap();

        let backup = backup_profile(&root, "0xabc").unwrap();
        assert!(!backup.is_empty());
        // The failed restore leaves a partial folder in place of the profile.
        std::fs::remove_dir_all(&profile).unwrap();
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join("partial"), b"new").unwrap();

        restore_profile_backup(&root, "0xabc", &backup).unwrap();
        assert_eq!(
            std::fs::read(profile.join("db").join("messages")).unwrap(),
            b"old"
        );
        assert_eq!(std::fs::read(profile.join("key")).unwrap(), b"secret");
        assert!(!profile.join("partial").exists());
        assert!(!Path::new(&backup).exists(), "the snapshot moved back");

        // A snapshot outside the backup directory is refused.
        let other = root.join("keystore").join("0xabc");
        let snapshot = backup_profile(&root, "0xabc").unwrap();
        assert!(restore_profile_backup(&root, "0xabc", other.to_str().unwrap()).is_err());
        discard_profile_backup(&root, &snapshot).unwrap();
        assert!(
            std::fs::read_dir(backups_root(&root))
                .unwrap()
                .next()
                .is_none()
        );

        // A missing profile folder is not an error and makes no snapshot.
        assert_eq!(backup_profile(&root, "0xmissing").unwrap(), "");
        let _ = std::fs::remove_dir_all(&root);
    }
}
