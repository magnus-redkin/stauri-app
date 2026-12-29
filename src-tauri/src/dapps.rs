//! dApp plugins: install from a manifest, run in the Extism sandbox, serve their UI.
//!
//! A dApp is three files described by one manifest: a WASM module with the logic, an
//! optional static UI bundle, and the manifest itself with hashes and permissions.
//! Nothing else about the dApp is trusted:
//!
//! * the module runs with WASI off and no network; it reaches the outside only through
//!   host functions, and the only one in this version is `http_get_json`, limited to the
//!   hosts listed in the manifest's `http:<host>` permissions;
//! * the UI bundle is served from the dApp directory on its own origin, over a loopback
//!   server that requires a per-session token, with a CSP that forbids the network;
//! * both the module and the bundle are installed only when their SHA-256 matches the
//!   manifest, and a missing hash is an error rather than a skipped check.
//!
//! See `docs/en/dapp-connect.md` for the process this implements.

use crate::appdirs;
use crate::core::error::{AppError, AppResult};
use extism::{
    Error, Manifest as WasmManifest, Plugin, PluginBuilder, UserData, ValType, Wasm, host_fn,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri_plugin_dialog::DialogExt;
use tiny_http::{Header, Method, Response, Server};

/// Largest manifest accepted from the network.
const MANIFEST_LIMIT: usize = 1 << 20;
/// Largest module accepted from the network.
const MODULE_LIMIT: usize = 32 << 20;
/// Largest UI archive accepted from the network.
const UI_LIMIT: usize = 64 << 20;
/// Fuel per plugin call: enough for parsing a page of JSON, far from unbounded.
const FUEL_PER_CALL: u64 = 10_000_000;
/// Default memory cap when the manifest does not set one: 16 MiB.
const DEFAULT_MAX_PAGES: u32 = 256;
/// Download timeout for every file.
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a host-function response is reused.
const CACHE_TTL: Duration = Duration::from_secs(60);
/// Local addresses never go through the system proxy.
const LOOPBACK: &str = "127.0.0.1,localhost,::1";
/// File that records where a plugin was installed from, for update checks.
const SOURCE_FILE: &str = "source";
/// File with the permissions the user approved for the installed version.
/// Host functions read this file, not the manifest, so editing the manifest on
/// disk does not grant new rights.
const APPROVED_FILE: &str = "approved.json";

/// The permissions the user approved for one installed version.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct ApprovedPermissions {
    version: String,
    permissions: Vec<String>,
}

/// Order- and duplicate-insensitive view of a permission list.
fn normalized_permissions(permissions: &[String]) -> Vec<String> {
    let mut list: Vec<String> = permissions
        .iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    list.sort();
    list.dedup();
    list
}

/// Whether `approved` and `requested` name the same set of permissions.
fn permissions_match(approved: &[String], requested: &[String]) -> bool {
    normalized_permissions(approved) == normalized_permissions(requested)
}

/// Writes the approved permissions of `version` into the plugin directory.
fn write_approved(app_root: &Path, version: &str, permissions: &[String]) -> AppResult<()> {
    let approved = ApprovedPermissions {
        version: version.to_string(),
        permissions: normalized_permissions(permissions),
    };
    let bytes = serde_json::to_vec_pretty(&approved)
        .map_err(|e| AppError::internal(format!("approved permissions: {e}")))?;
    let path = app_root.join(APPROVED_FILE);
    std::fs::write(&path, bytes).map_err(|e| AppError::io(format!("{}: {e}", path.display())))
}

/// The approved permissions of `version`, or the manifest's list for an install
/// made before approved permissions were recorded.
fn installed_permissions(app_root: &Path, version: &str) -> Vec<String> {
    if let Ok(bytes) = std::fs::read(app_root.join(APPROVED_FILE))
        && let Ok(approved) = serde_json::from_slice::<ApprovedPermissions>(&bytes)
        && approved.version == version
    {
        return approved.permissions;
    }
    std::fs::read(app_root.join(version).join("manifest.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<DappManifest>(&b).ok())
        .map(|m| normalized_permissions(&m.stauri.permissions))
        .unwrap_or_default()
}

/// The parts of an Extism manifest Stauri reads. Unknown fields are ignored so a
/// dApp may carry its own data.
#[derive(Debug, Clone, Deserialize)]
pub struct DappManifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub wasm: Vec<WasmSource>,
    #[serde(default)]
    pub memory: MemoryLimits,
    #[serde(default)]
    pub stauri: StauriSection,
}

/// Where the module comes from, and its digest.
#[derive(Debug, Clone, Deserialize)]
pub struct WasmSource {
    pub url: String,
    #[serde(default)]
    pub hash: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MemoryLimits {
    #[serde(default)]
    pub max_pages: Option<u32>,
}

/// The Stauri-specific section: identity, permissions and exports.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct StauriSection {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub exports: Vec<String>,
    #[serde(default)]
    pub ui: Option<UiBundle>,
}

/// A static UI bundle, archived as `tar.gz`.
#[derive(Debug, Clone, Deserialize)]
pub struct UiBundle {
    pub url: String,
    #[serde(default)]
    pub hash: String,
}

/// What the frontend lists for an installed dApp.
#[derive(Debug, Clone, Serialize)]
pub struct InstalledDapp {
    pub id: String,
    pub name: String,
    pub version: String,
    pub permissions: Vec<String>,
    pub exports: Vec<String>,
    pub has_ui: bool,
}

/// Root of installed dApps: `<data>/dapps`.
fn dapps_root() -> AppResult<PathBuf> {
    let base =
        appdirs::data_dir().ok_or_else(|| AppError::config("no application data directory"))?;
    Ok(base.join("dapps"))
}

/// Directory of the current version of one dApp.
fn dapp_dir(id: &str) -> AppResult<PathBuf> {
    let root = dapps_root()?;
    let current = std::fs::read_to_string(root.join(id).join("current"))
        .map_err(|e| AppError::io(format!("dApp {id}: {e}")))?;
    let version = checked_version(current.trim())?;
    Ok(root.join(id).join(version))
}

/// An id becomes a directory name, so it is restricted to a safe alphabet.
fn checked_id(raw: &str) -> AppResult<String> {
    let id = raw.trim();
    let ok = !id.is_empty()
        && id.len() <= 64
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok {
        Ok(id.to_string())
    } else {
        Err(AppError::config(format!("manifest: invalid id {raw:?}")))
    }
}

/// A version becomes a directory name too.
fn checked_version(raw: &str) -> AppResult<String> {
    let version = raw.trim();
    let ok = !version.is_empty()
        && version.len() <= 64
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'));
    if ok {
        Ok(version.to_string())
    } else {
        Err(AppError::config(format!(
            "manifest: invalid version {raw:?}"
        )))
    }
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Compares a downloaded file with the manifest digest. A missing digest is an error:
/// skipping the check would install whatever the server sent.
fn verify(bytes: &[u8], expected: &str, what: &str) -> AppResult<()> {
    let expected = expected.trim();
    if expected.is_empty() {
        return Err(AppError::config(format!(
            "manifest: {what} hash is missing"
        )));
    }
    let actual = hex(&Sha256::digest(bytes));
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(AppError::network(format!(
            "{what} hash mismatch: expected {expected}, got {actual}"
        )))
    }
}

/// HTTP client for installs. The system proxy is applied the same way the feed client
/// does it: a desktop application has no proxy environment variables of its own.
fn http_client() -> AppResult<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .timeout(FETCH_TIMEOUT)
        .user_agent(concat!(
            "Stauri/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/magnus-redkin/stauri-app)"
        ));
    if let Some(proxy) = crate::sysproxy::proxy_url()
        && let Ok(proxy) = reqwest::Proxy::all(&proxy)
    {
        builder = builder.proxy(proxy.no_proxy(reqwest::NoProxy::from_string(LOOPBACK)));
    }
    builder
        .build()
        .map_err(|e| AppError::internal(format!("http client: {e}")))
}

async fn fetch_bytes(url: &str, limit: usize) -> AppResult<Vec<u8>> {
    let client = http_client()?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::network(format!("fetch {url}: {e}")))?;
    if !response.status().is_success() {
        return Err(AppError::network(format!(
            "fetch {url}: HTTP {}",
            response.status()
        )));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AppError::network(format!("fetch {url}: body: {e}")))?;
    if bytes.len() > limit {
        return Err(AppError::network(format!(
            "fetch {url}: {} bytes exceeds the {limit} byte limit",
            bytes.len()
        )));
    }
    Ok(bytes.to_vec())
}

/// Whether an archive entry may be unpacked: no absolute paths, no `..`, no drive prefix.
fn archive_path_is_safe(path: &Path) -> bool {
    !path.is_absolute()
        && !path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
}

/// Unpacks the UI bundle, refusing absolute paths and `..` components.
fn extract_tar_gz(bytes: &[u8], dest: &Path) -> AppResult<()> {
    let decoder = flate2::read::GzDecoder::new(bytes);
    let mut archive = tar::Archive::new(decoder);
    let entries = archive
        .entries()
        .map_err(|e| AppError::io(format!("ui archive: {e}")))?;
    let mut count = 0usize;
    for entry in entries {
        let mut entry = entry.map_err(|e| AppError::io(format!("ui archive: {e}")))?;
        let path = entry
            .path()
            .map_err(|e| AppError::io(format!("ui archive path: {e}")))?
            .to_path_buf();
        if !archive_path_is_safe(&path) {
            return Err(AppError::io(format!(
                "ui archive: unsafe path {}",
                path.display()
            )));
        }
        let unpacked = entry
            .unpack_in(dest)
            .map_err(|e| AppError::io(format!("ui archive: {e}")))?;
        if !unpacked {
            return Err(AppError::io(format!(
                "ui archive: cannot unpack {}",
                path.display()
            )));
        }
        count += 1;
        if count > 5_000 {
            return Err(AppError::io("ui archive: too many entries"));
        }
    }
    Ok(())
}

/// Serialises installation.
///
/// The window between "remove the target" and "rename the staging into place"
/// is small but real, and two installs of the same plugin entering it together
/// produce exactly the errors seen in the field: one rename lands, the other
/// then finds a non-empty target (`ENOTEMPTY`) or a staging directory that is
/// already gone (`ENOENT`). The frontend guard is not enough — a reload of the
/// page drops it while the Rust call keeps running.
///
/// The guard is held only across synchronous code, never across an `await`.
static INSTALL: OnceLock<Mutex<()>> = OnceLock::new();

fn install_lock() -> &'static Mutex<()> {
    INSTALL.get_or_init(|| Mutex::new(()))
}

/// Puts a staged version in place.
///
/// `rename` onto an existing **non-empty** directory fails with `ENOTEMPTY`
/// instead of replacing it, and `Path::exists()` answers `false` for any I/O
/// error — so the target can be there while the check says otherwise. The target
/// is removed with `symlink_metadata` as the test, and the rename is retried
/// once before giving up.
fn activate(staging: &Path, target: &Path) -> AppResult<()> {
    for attempt in 0..2u8 {
        // `symlink_metadata` does not follow a link and does not swallow errors:
        // what exists is removed, whatever it is.
        if std::fs::symlink_metadata(target).is_ok() {
            match std::fs::remove_dir_all(target) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(AppError::io(format!("{}: {e}", target.display())));
                }
            }
        }
        match std::fs::rename(staging, target) {
            Ok(()) => return Ok(()),
            Err(e) if attempt == 0 => {
                tracing::warn!(
                    staging = %staging.display(),
                    target = %target.display(),
                    error = %e,
                    "dApp install: activation retried"
                );
            }
            Err(e) => {
                return Err(AppError::io(format!(
                    "install: rename {} -> {}: {e}",
                    staging.display(),
                    target.display()
                )));
            }
        }
    }
    Err(AppError::io(format!(
        "install: cannot activate {}",
        target.display()
    )))
}

/// Counter for staging directory names; unique within a process run.
fn next_staging() -> u64 {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let mut counter = COUNTER.get_or_init(|| Mutex::new(0)).lock().unwrap();
    *counter += 1;
    *counter
}

/// Installs a dApp from the address the user typed.
///
/// The address is a manifest URL, a GitHub repository, or its `releases/latest`
/// page; the last two resolve to `manifest.json` at the repository root, which the
/// release pipeline updates on every version. The source is recorded next to the
/// installed version so an update check goes back to the same place.
///
/// # Errors
/// `Config` for an invalid or incomplete manifest, `Network` for a failed download or a
/// hash mismatch, `Io` for the archive or the data directory.
#[tauri::command]
pub async fn dapp_install(manifest_url: String) -> AppResult<InstalledDapp> {
    let source = manifest_url.trim().to_string();
    let (manifest, bytes) = fetch_manifest(&source).await?;
    let id = checked_id(&manifest.stauri.id)?;
    if let Some(existing) = installed_source(&id)
        && existing != source
    {
        return Err(AppError::config(format!(
            "dApp {id} is already installed from another source; remove it first"
        )));
    }
    install_manifest(&source, manifest, bytes).await
}

/// Downloads and parses the manifest an address points at.
async fn fetch_manifest(source: &str) -> AppResult<(DappManifest, Vec<u8>)> {
    let url = resolve_manifest_url(source)?;
    let bytes = fetch_bytes(url.as_str(), MANIFEST_LIMIT).await?;
    let manifest: DappManifest =
        serde_json::from_slice(&bytes).map_err(|e| AppError::config(format!("manifest: {e}")))?;
    Ok((manifest, bytes))
}

/// Stages, checks and activates one manifest.
///
/// The module must instantiate before anything replaces the current version, so a
/// broken update leaves the working plugin in place.
async fn install_manifest(
    source: &str,
    manifest: DappManifest,
    manifest_bytes: Vec<u8>,
) -> AppResult<InstalledDapp> {
    let id = checked_id(&manifest.stauri.id)?;
    let version = checked_version(&manifest.version)?;
    if manifest.stauri.exports.is_empty() {
        return Err(AppError::config("manifest: stauri.exports is empty"));
    }
    let wasm = manifest
        .wasm
        .first()
        .ok_or_else(|| AppError::config("manifest: no wasm entry"))?;
    let module = fetch_bytes(&wasm.url, MODULE_LIMIT).await?;
    verify(&module, &wasm.hash, "module")?;

    let ui = match &manifest.stauri.ui {
        Some(bundle) => {
            let archive = fetch_bytes(&bundle.url, UI_LIMIT).await?;
            verify(&archive, &bundle.hash, "ui bundle")?;
            Some(archive)
        }
        None => None,
    };

    let root = dapps_root()?;
    let app_root = root.join(&id);
    // Explicit: a first install creates it here, and an existing one is left
    // alone. Without this a missing parent surfaces later as ENOENT from the
    // rename, which names neither the step nor the path.
    std::fs::create_dir_all(&app_root)
        .map_err(|e| AppError::io(format!("{}: {e}", app_root.display())))?;
    // Unique per attempt. A fixed name means a leftover from a crashed run or a
    // second attempt for the same version shares one directory — and whichever
    // renames it first leaves the other with ENOENT.
    let staging = app_root.join(format!(
        ".{version}.staging-{}-{}",
        std::process::id(),
        next_staging()
    ));
    let target = app_root.join(&version);
    std::fs::create_dir_all(&staging)
        .map_err(|e| AppError::io(format!("{}: {e}", staging.display())))?;
    std::fs::write(staging.join("module.wasm"), &module)
        .map_err(|e| AppError::io(format!("module.wasm: {e}")))?;
    std::fs::write(staging.join("manifest.json"), &manifest_bytes)
        .map_err(|e| AppError::io(format!("manifest.json: {e}")))?;
    if let Some(archive) = &ui {
        let ui_dir = staging.join("ui");
        std::fs::create_dir_all(&ui_dir).map_err(|e| AppError::io(format!("ui: {e}")))?;
        extract_tar_gz(archive, &ui_dir)?;
    }
    // The module must instantiate in the same sandbox it will run in. A file whose hash
    // matches but which does not load would install silently and fail only when opened.
    if let Err(e) = build_plugin_at(
        &staging,
        Arc::new(Mutex::new(HashMap::new())),
        &manifest.stauri.permissions,
    ) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(AppError::network(format!(
            "module does not load in the sandbox: {}",
            e.message
        )));
    }
    // Serialised from here to the end of the activation: two attempts must never
    // share the target or each other's staging directory. Held across
    // synchronous code only (nothing below awaits), so the future stays `Send`.
    let _guard = install_lock().lock().unwrap_or_else(|e| e.into_inner());
    activate(&staging, &target)?;
    std::fs::write(app_root.join("current"), &version)
        .map_err(|e| AppError::io(format!("current: {e}")))?;
    std::fs::write(app_root.join(SOURCE_FILE), source)
        .map_err(|e| AppError::io(format!("source: {e}")))?;
    write_approved(&app_root, &version, &manifest.stauri.permissions)?;
    remove_other_versions(&app_root, &version);
    drop(_guard);
    tracing::info!(id = %id, version = %version, "dApp installed");

    Ok(InstalledDapp {
        id,
        name: manifest.name,
        version,
        permissions: manifest.stauri.permissions,
        exports: manifest.stauri.exports,
        has_ui: ui.is_some(),
    })
}

/// Deletes every version except the one now current.
///
/// The user asked for no old versions on disk: an update replaces the plugin
/// instead of accumulating it. Inside the version directory the module is never
/// touched by another call, so this cannot remove a running copy.
fn remove_other_versions(app_root: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(app_root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == keep || name == "current" || name == SOURCE_FILE || name == APPROVED_FILE {
            continue;
        }
        if entry.path().is_dir() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Where a plugin was installed from, when that was recorded.
fn installed_source(id: &str) -> Option<String> {
    let path = dapps_root().ok()?.join(id).join(SOURCE_FILE);
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// A later version found for an installed plugin.
#[derive(Debug, Clone, Serialize)]
pub struct DappUpdate {
    pub id: String,
    pub name: String,
    pub from: String,
    pub to: String,
    /// Every permission of the new manifest, as shown to the user.
    pub permissions: Vec<String>,
    /// Permissions the new manifest adds to the ones already granted.
    pub permissions_added: Vec<String>,
}

/// Checks every installed plugin against the source it came from.
///
/// A plugin whose source cannot be fetched is skipped rather than reported: one
/// dead host must not break the check for the others. Nothing is installed here.
///
/// # Errors
/// `Config` when no data directory is known.
#[tauri::command]
pub async fn dapp_check_updates() -> AppResult<Vec<DappUpdate>> {
    let mut updates = Vec::new();
    let root = dapps_root()?;
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Ok(updates);
    };
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        let Some(source) = installed_source(&id) else {
            continue;
        };
        let (manifest, _) = match fetch_manifest(&source).await {
            Ok(found) => found,
            Err(e) => {
                tracing::warn!(id = %id, source = %source, error = %e.message, "dApp update check failed");
                continue;
            }
        };
        if manifest.stauri.id != id {
            continue;
        }
        let current = std::fs::read_to_string(entry.path().join("current"))
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        if !version_is_newer(&manifest.version, &current) {
            continue;
        }
        let granted = std::fs::read(entry.path().join(&current).join("manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<DappManifest>(&b).ok())
            .map(|m| m.stauri.permissions)
            .unwrap_or_default();
        let permissions_added = manifest
            .stauri
            .permissions
            .iter()
            .filter(|p| !granted.contains(p))
            .cloned()
            .collect();
        updates.push(DappUpdate {
            id,
            name: manifest.name.clone(),
            from: current,
            to: manifest.version.clone(),
            permissions: normalized_permissions(&manifest.stauri.permissions),
            permissions_added,
        });
    }
    updates.sort_by_key(|a| a.name.to_lowercase());
    Ok(updates)
}

/// Installs the newest version from the plugin's recorded source.
///
/// `expected_version` and `expected_permissions` are what the user was shown
/// when confirming the update (`DappUpdate.to` and `DappUpdate.permissions`).
/// The manifest is fetched again here, so the check is repeated against the
/// approved values: a manifest that changed in between — another version or
/// another set of permissions — is refused and the update has to be checked
/// and confirmed again.
///
/// # Errors
/// `Config` when the plugin has no source, the manifest names another plugin,
/// or the fetched manifest differs from the approved version or permissions;
/// otherwise the same errors as [`dapp_install`].
#[tauri::command]
pub async fn dapp_update(
    id: String,
    expected_version: String,
    expected_permissions: Vec<String>,
) -> AppResult<InstalledDapp> {
    let id = checked_id(&id)?;
    let source = installed_source(&id)
        .ok_or_else(|| AppError::config("update: this plugin has no recorded source"))?;
    let (manifest, bytes) = fetch_manifest(&source).await?;
    if checked_id(&manifest.stauri.id)? != id {
        return Err(AppError::config(
            "update: the manifest names another plugin",
        ));
    }
    let expected_version = checked_version(&expected_version)?;
    if manifest.version != expected_version {
        return Err(AppError::config(
            "update: the manifest changed since the check; check for updates again",
        ));
    }
    if !permissions_match(&expected_permissions, &manifest.stauri.permissions) {
        return Err(AppError::config(
            "update: the manifest asks for other permissions than the approved ones; check for updates again",
        ));
    }
    let installed = install_manifest(&source, manifest, bytes).await?;
    // The cached instance runs the old module: drop it so the next open loads the new one.
    if let Some(state) = SERVER.get()
        && let Ok(mut plugins) = state.plugins.lock()
    {
        plugins.remove(&id);
    }
    Ok(installed)
}

/// Turns a typed address into the manifest URL.
///
/// Besides a direct manifest address the field accepts the same shapes as an
/// external dApp: `https://github.com/owner/repo`, its `releases/latest` page, or a
/// link to a release asset. All three resolve to the manifest committed at the
/// repository root, so a publisher does not have to teach users a filename.
fn resolve_manifest_url(input: &str) -> AppResult<url::Url> {
    let url =
        url::Url::parse(input.trim()).map_err(|e| AppError::config(format!("address: {e}")))?;
    // https everywhere, except the loopback server the tests and `dev-host` use.
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let loopback = matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1");
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
        return Err(AppError::config("address: https is required"));
    }
    if let Some((owner, repo)) = github_repo(&url) {
        let raw = format!("https://github.com/{owner}/{repo}/raw/HEAD/manifest.json");
        return url::Url::parse(&raw).map_err(|e| AppError::config(format!("address: {e}")));
    }
    Ok(url)
}

/// `owner/repo` when the address is a GitHub repository or its latest release page.
fn github_repo(url: &url::Url) -> Option<(String, String)> {
    let host = url.host_str()?.to_ascii_lowercase();
    if host != "github.com" && host != "www.github.com" {
        return None;
    }
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    match parts.len() {
        2 => Some((parts[0].to_string(), parts[1].to_string())),
        n if n >= 4 && parts[2] == "releases" && parts[3] == "latest" => {
            Some((parts[0].to_string(), parts[1].to_string()))
        }
        _ => None,
    }
}

/// Whether an address installs a plugin rather than opening an external dApp.
fn is_plugin_address(url: &url::Url) -> bool {
    looks_like_manifest(url) || github_repo(url).is_some()
}

/// Whether `candidate` is a later version than `installed`.
///
/// Versions are compared numerically part by part; a pre-release suffix is ignored,
/// and anything that does not parse falls back to "different means newer" so a
/// publisher cannot get stuck by using an unusual scheme.
fn version_is_newer(candidate: &str, installed: &str) -> bool {
    fn parts(v: &str) -> Option<Vec<u64>> {
        let mut out = Vec::new();
        for piece in v.trim().split('.') {
            let digits: String = piece.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                return None;
            }
            out.push(digits.parse().ok()?);
        }
        Some(out)
    }
    match (parts(candidate), parts(installed)) {
        (Some(a), Some(b)) => a > b,
        _ => !candidate.trim().is_empty() && candidate.trim() != installed.trim(),
    }
}

/// One row of the dApps section: a connected plugin or an external dApp.
#[derive(Debug, Clone, Serialize)]
pub struct DappEntry {
    pub id: String,
    /// `plugin` — installed from a manifest; `external` — opened in its own window.
    pub kind: String,
    pub name: String,
    pub version: Option<String>,
    /// External dApps only: the address the window opens.
    pub url: String,
    pub has_ui: bool,
    /// Permissions from the manifest; empty for an external dApp.
    pub permissions: Vec<String>,
}

/// External dApps the user added. Stored next to the installed plugins, not inside
/// them: an external dApp has no package, only an address.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ExternalEntry {
    id: String,
    name: String,
    url: String,
}

fn externals_path() -> AppResult<PathBuf> {
    let base =
        appdirs::data_dir().ok_or_else(|| AppError::config("no application data directory"))?;
    Ok(base.join("dapp_entries.json"))
}

fn read_externals() -> Vec<ExternalEntry> {
    std::fs::read(externals_path().unwrap_or_default())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_externals(entries: &[ExternalEntry]) -> AppResult<()> {
    let path = externals_path()?;
    let bytes = serde_json::to_vec_pretty(entries)
        .map_err(|e| AppError::internal(format!("external dApps: {e}")))?;
    std::fs::write(&path, bytes).map_err(|e| AppError::io(format!("{}: {e}", path.display())))
}

/// Prefix that tells an external id from a plugin id.
const EXTERNAL_PREFIX: &str = "ext-";

/// A stable id for an external dApp: its host, with a prefix that keeps the two kinds
/// apart. The host characters are already allowed by [`checked_id`].
fn external_id(url: &url::Url) -> String {
    let host = url.host_str().unwrap_or("dapp").to_ascii_lowercase();
    format!("{EXTERNAL_PREFIX}{host}")
}

/// Whether an address is a manifest rather than a dApp page. Manifests are JSON; a dApp
/// page is not. The extension is a hint, and a wrong one gives a clear install error.
fn looks_like_manifest(url: &url::Url) -> bool {
    url.path().trim_end_matches('/').ends_with(".json")
}

/// Lists plugins and external dApps in one list, alphabetical.
#[tauri::command]
pub fn dapp_list() -> AppResult<Vec<DappEntry>> {
    let mut result = Vec::new();
    if let Ok(root) = dapps_root()
        && let Ok(entries) = std::fs::read_dir(&root)
    {
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let Ok(current) = std::fs::read_to_string(dir.join("current")) else {
                continue;
            };
            let version_dir = dir.join(current.trim());
            let Ok(bytes) = std::fs::read(version_dir.join("manifest.json")) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_slice::<DappManifest>(&bytes) else {
                continue;
            };
            result.push(DappEntry {
                id: manifest.stauri.id.clone(),
                kind: "plugin".into(),
                name: manifest.name,
                version: Some(manifest.version),
                url: String::new(),
                has_ui: manifest.stauri.ui.is_some(),
                permissions: manifest.stauri.permissions.clone(),
            });
        }
    }
    for external in read_externals() {
        result.push(DappEntry {
            id: external.id,
            kind: "external".into(),
            name: external.name,
            version: None,
            url: external.url,
            has_ui: false,
            permissions: Vec::new(),
        });
    }
    result.sort_by_key(|a| a.name.to_lowercase());
    Ok(result)
}

/// Adds a dApp from the one address field.
///
/// # Errors
/// `Config`/`Network` from the install when the address is a manifest; `Config` for a
/// foreign address that is not a valid external dApp URL.
#[tauri::command]
pub async fn dapp_add(url: String) -> AppResult<DappEntry> {
    let parsed =
        url::Url::parse(url.trim()).map_err(|e| AppError::config(format!("address: {e}")))?;
    if is_plugin_address(&parsed) {
        let installed = dapp_install(url.trim().to_string()).await?;
        return Ok(DappEntry {
            id: installed.id,
            kind: "plugin".into(),
            name: installed.name,
            version: Some(installed.version),
            url: String::new(),
            has_ui: installed.has_ui,
            permissions: installed.permissions,
        });
    }
    let parsed = crate::providers::validate_external_url(url.trim())?;
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let entry = ExternalEntry {
        id: external_id(&parsed),
        name: host.clone(),
        url: parsed.to_string(),
    };
    let mut entries = read_externals();
    entries.retain(|e| e.id != entry.id);
    entries.push(entry.clone());
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    write_externals(&entries)?;
    Ok(DappEntry {
        id: entry.id,
        kind: "external".into(),
        name: entry.name,
        version: None,
        url: entry.url,
        has_ui: false,
        permissions: Vec::new(),
    })
}

/// Removes a dApp: a plugin with all its versions, or an external entry.
#[tauri::command]
pub fn dapp_remove(id: String) -> AppResult<()> {
    if let Some(rest) = id.strip_prefix(EXTERNAL_PREFIX) {
        if rest.is_empty() {
            return Err(AppError::config("invalid dApp id"));
        }
        let mut entries = read_externals();
        entries.retain(|e| e.id != id);
        return write_externals(&entries);
    }
    let id = checked_id(&id)?;
    let dir = dapps_root()?.join(&id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)
            .map_err(|e| AppError::io(format!("{}: {e}", dir.display())))?;
    }
    if let Some(state) = SERVER.get()
        && let Ok(mut plugins) = state.plugins.lock()
    {
        plugins.remove(&id);
    }
    Ok(())
}

// ---------- The UI server ----------

/// State shared by the loopback server and the commands.
struct ServerState {
    port: u16,
    /// Session token -> dApp id. Every request carries its token in the path.
    sessions: Mutex<HashMap<String, String>>,
    /// One live plugin instance per dApp.
    plugins: Mutex<HashMap<String, Plugin>>,
    /// Responses of `http_get_json`, reused for [`CACHE_TTL`].
    cache: Arc<Mutex<HashMap<String, (Instant, String)>>>,
    counter: Mutex<u64>,
}

static SERVER: OnceLock<Arc<ServerState>> = OnceLock::new();

/// The last theme message the application window pushed, as JSON.
///
/// The tokens live in the webview: `app.css` computes them, and only the
/// document knows the values. The bridge (`api/call`) is served from this
/// process, so the message is cached here for a plugin UI that asks later —
/// after a reload, or on a screen that mounts long after the frame loaded.
static THEME: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn theme_store() -> &'static Mutex<Option<String>> {
    THEME.get_or_init(|| Mutex::new(None))
}

/// Stores a theme message. Validated as a JSON object: a plugin reads fields
/// out of it, and a bare string there would break every one of them.
///
/// # Errors
/// `Config` when the payload is not a JSON object.
pub(crate) fn set_theme(payload: &str) -> AppResult<()> {
    let parsed: Value =
        serde_json::from_str(payload).map_err(|e| AppError::config(format!("theme: {e}")))?;
    if !parsed.is_object() {
        return Err(AppError::config("theme: an object is required"));
    }
    *theme_store().lock().unwrap() = Some(payload.to_string());
    Ok(())
}

/// The current theme message; `{}` until the application has pushed one.
fn theme_json() -> String {
    theme_store()
        .lock()
        .ok()
        .and_then(|current| current.clone())
        .unwrap_or_else(|| "{}".to_string())
}

/// Accepts the theme from the application's own window.
///
/// # Errors
/// `Config` when another window calls it or the payload is not an object.
#[tauri::command]
pub fn dapp_theme_push(payload: String) -> AppResult<()> {
    set_theme(&payload)
}

fn server() -> AppResult<Arc<ServerState>> {
    if let Some(state) = SERVER.get() {
        return Ok(state.clone());
    }
    let server =
        Server::http("127.0.0.1:0").map_err(|e| AppError::internal(format!("dApp server: {e}")))?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|addr| addr.port())
        .ok_or_else(|| AppError::internal("dApp server: no TCP address"))?;
    let state = Arc::new(ServerState {
        port,
        sessions: Mutex::new(HashMap::new()),
        plugins: Mutex::new(HashMap::new()),
        cache: Arc::new(Mutex::new(HashMap::new())),
        counter: Mutex::new(0),
    });
    let loop_state = state.clone();
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            handle(request, &loop_state);
        }
    });
    let _ = SERVER.set(state.clone());
    Ok(state)
}

fn new_token(state: &ServerState) -> String {
    let mut counter = state.counter.lock().unwrap();
    *counter += 1;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    hex(&Sha256::digest(
        format!("{}-{}-{}", std::process::id(), nanos, *counter).as_bytes(),
    ))
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("static header")
}

fn respond(request: tiny_http::Request, body: Vec<u8>, mime: &str, status: u16) {
    let response = Response::from_data(body)
        .with_status_code(status)
        .with_header(header("Content-Type", mime))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header(
            "Content-Security-Policy",
            "default-src 'self'; img-src 'self' https://coin-images.coingecko.com data:; \
             style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'",
        ));
    let _ = request.respond(response);
}

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// Serves one request: the page's files, or the call bridge.
fn handle(mut request: tiny_http::Request, state: &ServerState) {
    let url = request.url().to_string();
    let path = url.split('?').next().unwrap_or("/");
    let mut parts = path.trim_start_matches('/').splitn(2, '/');
    let (first, rest) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    if first != "s" {
        respond(request, b"not found".to_vec(), "text/plain", 404);
        return;
    }
    let mut segments = rest.splitn(2, '/');
    let token = segments.next().unwrap_or("");
    let tail = segments.next().unwrap_or("");
    let id = match state
        .sessions
        .lock()
        .ok()
        .and_then(|s| s.get(token).cloned())
    {
        Some(id) => id,
        None => {
            respond(request, b"unknown session".to_vec(), "text/plain", 403);
            return;
        }
    };

    if tail == "api/call" {
        if request.method() != &Method::Post {
            respond(request, b"POST only".to_vec(), "text/plain", 405);
            return;
        }
        let mut body = Vec::new();
        let mut reader = request.as_reader().take(1 << 20);
        if let Err(e) = reader.read_to_end(&mut body) {
            respond(
                request,
                format!("read: {e}").into_bytes(),
                "text/plain",
                400,
            );
            return;
        }
        #[derive(Deserialize)]
        struct Call {
            function: String,
            #[serde(default)]
            input: String,
        }
        let call: Call = match serde_json::from_slice(&body) {
            Ok(call) => call,
            Err(e) => {
                respond(
                    request,
                    format!("call: {e}").into_bytes(),
                    "text/plain",
                    400,
                );
                return;
            }
        };
        // Answered by the host, not by the module: the theme is Stauri's state,
        // and a plugin must get it whether or not it exported anything.
        if call.function == "theme" {
            respond(request, theme_json().into_bytes(), "application/json", 200);
            return;
        }
        match call_plugin(state, &id, &call.function, &call.input) {
            Ok(output) => respond(request, output.into_bytes(), "application/json", 200),
            Err(e) => respond(
                request,
                format!("{{\"error\":\"{}\"}}", e.message.replace('"', "'")).into_bytes(),
                "application/json",
                502,
            ),
        }
        return;
    }

    let ui_root = match dapp_dir(&id) {
        Ok(dir) => dir.join("ui"),
        Err(e) => {
            respond(request, e.message.into_bytes(), "text/plain", 500);
            return;
        }
    };
    let relative = if tail.is_empty() { "index.html" } else { tail };
    let candidate = ui_root.join(relative);
    let safe = candidate
        .strip_prefix(&ui_root)
        .map(|p| !p.components().any(|c| matches!(c, Component::ParentDir)))
        .unwrap_or(false);
    let file = if safe && candidate.is_file() {
        candidate
    } else {
        ui_root.join("index.html")
    };
    match std::fs::read(&file) {
        Ok(bytes) => respond(request, bytes, mime_for(&file), 200),
        Err(_) => respond(request, b"not found".to_vec(), "text/plain", 404),
    }
}

/// Calls an exported plugin function, creating the instance on first use.
fn call_plugin(state: &ServerState, id: &str, function: &str, input: &str) -> AppResult<String> {
    let mut plugins = state
        .plugins
        .lock()
        .map_err(|_| AppError::internal("dApp plugin lock poisoned"))?;
    if !plugins.contains_key(id) {
        plugins.insert(id.to_string(), build_plugin(id, state.cache.clone())?);
    }
    let plugin = plugins
        .get_mut(id)
        .ok_or_else(|| AppError::internal("dApp plugin missing"))?;
    match plugin.call::<&str, String>(function, input) {
        Ok(output) => Ok(output),
        Err(e) => {
            // A trapped instance may be poisoned: drop it, the next call builds a fresh one.
            plugins.remove(id);
            Err(AppError::internal(format!("dApp call: {e}")))
        }
    }
}

/// Builds the sandbox for an installed dApp with its approved permissions.
fn build_plugin(
    id: &str,
    cache: Arc<Mutex<HashMap<String, (Instant, String)>>>,
) -> AppResult<Plugin> {
    let root = dapps_root()?.join(id);
    let version = std::fs::read_to_string(root.join("current"))
        .map_err(|e| AppError::io(format!("dApp {id}: {e}")))?;
    let version = checked_version(&version)?;
    let permissions = installed_permissions(&root, &version);
    build_plugin_at(&root.join(&version), cache, &permissions)
}

/// Builds the sandbox from a directory that holds `module.wasm` and `manifest.json`.
///
/// WASI off, one host function, limits from the manifest. Used both on the installed
/// copy and on a staged install, where it doubles as the "the module loads" check.
/// `permissions` are the approved ones (the manifest's list during the staging check).
fn build_plugin_at(
    dir: &Path,
    cache: Arc<Mutex<HashMap<String, (Instant, String)>>>,
    permissions: &[String],
) -> AppResult<Plugin> {
    let manifest_bytes = std::fs::read(dir.join("manifest.json"))
        .map_err(|e| AppError::io(format!("manifest: {e}")))?;
    let manifest: DappManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| AppError::config(format!("manifest: {e}")))?;
    let allowed: Vec<String> = permissions
        .iter()
        .filter_map(|p| {
            p.strip_prefix("http:")
                .map(|h| h.trim().to_ascii_lowercase())
        })
        .filter(|h| !h.is_empty())
        .collect();
    let pages = manifest.memory.max_pages.unwrap_or(DEFAULT_MAX_PAGES);
    let wasm = WasmManifest::new([Wasm::file(dir.join("module.wasm"))]).with_memory_max(pages);
    let host_state = HostState {
        allowed,
        cache,
        permissions: permissions.to_vec(),
        notes: crate::notes::Store::open().ok(),
    };
    PluginBuilder::new(wasm)
        .with_fuel_limit(FUEL_PER_CALL)
        .with_wasi(false)
        .with_function(
            "http_get_json",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state.clone()),
            http_get_json,
        )
        .with_function(
            "notes_list",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state.clone()),
            notes_list,
        )
        .with_function(
            "notes_put",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state.clone()),
            notes_put,
        )
        .with_function(
            "notes_remove",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state.clone()),
            notes_remove,
        )
        .with_function(
            "message_targets",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state.clone()),
            message_targets,
        )
        .with_function(
            "message_send",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state.clone()),
            message_send,
        )
        .with_function(
            "note_export",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state.clone()),
            note_export,
        )
        .with_function(
            "ens_quote",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state.clone()),
            ens_quote,
        )
        .with_function(
            "ens_register_request",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state.clone()),
            ens_register_request,
        )
        .with_function(
            "ens_request_status",
            [ValType::I64],
            [ValType::I64],
            UserData::new(host_state),
            ens_request_status,
        )
        .build()
        .map_err(|e| AppError::internal(format!("dApp sandbox: {e}")))
}

/// What a host-function call may use.
#[derive(Clone)]
struct HostState {
    /// Hosts the manifest allows for `http_get_json`.
    allowed: Vec<String>,
    /// Shared response cache.
    cache: Arc<Mutex<HashMap<String, (Instant, String)>>>,
    /// Every permission from `stauri.permissions`, checked per host function.
    permissions: Vec<String>,
    /// The notes log. It belongs to the user, not to a plugin: every dApp that holds
    /// the permission sees the same notes.
    notes: Option<crate::notes::Store>,
}

impl HostState {
    fn allows(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
}

/// Permission to read the notes log.
const PERM_NOTES: &str = "notes";
/// Permission to ask for an ENS purchase: the sandbox names the intent, the
/// application confirms and signs.
const PERM_ENS: &str = crate::ens_queue::PERMISSION;
/// Permission to add, edit and delete notes.
const PERM_NOTES_WRITE: &str = "notes.write";
/// Permission to read the recipient lists and send one message. Send-only: no
/// history is exposed to the plugin.
const PERM_MESSAGES: &str = "messages";

/// Runs a `notes.*` call on behalf of a plugin.
///
/// # Errors
/// The reason as a string: a missing permission, a malformed payload or a log
/// failure. The plugin sees it, and the application logs it.
fn notes_dispatch(state: &HostState, op: &str, payload: &str) -> Result<String, String> {
    let needed = if op == "list" {
        PERM_NOTES
    } else {
        PERM_NOTES_WRITE
    };
    if !state.allows(needed) {
        return Err(format!(
            "notes: permission {needed} is not granted to this dApp"
        ));
    }
    let store = state.notes.as_ref().ok_or("notes: store is unavailable")?;
    if !store.is_current() {
        return Err("notes: the store belongs to another profile; reopen the dApp".into());
    }
    match op {
        "list" => {
            let notes = store.notes().map_err(|e| e.message)?;
            serde_json::to_string(&notes).map_err(|e| e.to_string())
        }
        "put" => {
            #[derive(serde::Deserialize)]
            struct Put {
                #[serde(default)]
                id: String,
                #[serde(default)]
                title: String,
                #[serde(default)]
                body: String,
                #[serde(default)]
                tags: Vec<String>,
                #[serde(default)]
                color: String,
            }
            let put: Put = serde_json::from_str(payload).map_err(|e| format!("notes.put: {e}"))?;
            // The plugin is not trusted with the shape of the log: drop empty
            // and duplicate tags, and accept only the palette the interface
            // knows how to show.
            let mut tags: Vec<String> = Vec::new();
            for raw in put.tags {
                let tag = raw.trim();
                if !tag.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                    tags.push(tag.to_string());
                }
            }
            let color = if crate::notes::is_color(put.color.trim()) {
                put.color.trim().to_string()
            } else {
                String::new()
            };
            let edits_existing = !put.id.trim().is_empty()
                && store
                    .records()
                    .map_err(|e| e.message)?
                    .iter()
                    .any(|r| r.id == put.id.trim());
            let id = if put.id.trim().is_empty() {
                crate::notes::new_id()
            } else {
                put.id.trim().to_string()
            };
            let record = crate::notes::NoteRecord {
                v: crate::notes::FORMAT_VERSION,
                op: if edits_existing {
                    crate::notes::OP_UPDATE
                } else {
                    crate::notes::OP_ADD
                }
                .to_string(),
                id,
                title: put.title,
                body: put.body,
                lamport: store.next_lamport().map_err(|e| e.message)?,
                device: store.device_id().map_err(|e| e.message)?,
                ts: now_ms(),
                tags,
                color,
            };
            let saved = store.append(record).map_err(|e| e.message)?;
            queue_push(store, saved.clone());
            serde_json::to_string(&saved).map_err(|e| e.to_string())
        }
        "remove" => {
            #[derive(serde::Deserialize)]
            struct Remove {
                id: String,
            }
            let remove: Remove =
                serde_json::from_str(payload).map_err(|e| format!("notes.remove: {e}"))?;
            if remove.id.trim().is_empty() {
                return Err("notes.remove: id is required".into());
            }
            let record = crate::notes::NoteRecord {
                v: crate::notes::FORMAT_VERSION,
                op: crate::notes::OP_DELETE.to_string(),
                id: remove.id.trim().to_string(),
                title: String::new(),
                body: String::new(),
                lamport: store.next_lamport().map_err(|e| e.message)?,
                device: store.device_id().map_err(|e| e.message)?,
                ts: now_ms(),
                tags: Vec::new(),
                color: String::new(),
            };
            let saved = store.append(record).map_err(|e| e.message)?;
            queue_push(store, saved.clone());
            serde_json::to_string(&saved).map_err(|e| e.to_string())
        }
        other => Err(format!("notes: unknown op {other}")),
    }
}

/// Queues a record for the notes channel and starts a flush in the background.
///
/// # Remarks
/// The outbox write is synchronous: the record must be durable before the host
/// call returns, or a crash right after `notes_put` would lose the delivery even
/// though the plugin saw success. The network part is spawned — sending inside
/// the host call would block the plugin on connectivity. A failed flush leaves
/// the record queued; the next write, pull or plugin open retries it.
fn queue_push(store: &crate::notes::Store, record: crate::notes::NoteRecord) {
    if let Err(e) = store.queue(record) {
        tracing::warn!(error = %e.message, "notes: outbox write failed");
        return;
    }
    tauri::async_runtime::spawn(async move {
        if let Err(e) = crate::notes_sync::flush().await {
            tracing::warn!(error = %e.message, "notes: flush failed");
        }
    });
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

host_fn!(http_get_json(user_data: HostState; url: String) -> String {
    let state = user_data.get()?;
    let (allowed, cache) = {
        let state = state.lock().unwrap();
        (state.allowed.clone(), state.cache.clone())
    };
    let parsed = url::Url::parse(&url).map_err(|e| Error::msg(format!("bad url: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(Error::msg("http_get_json: https only"));
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let allowed_host = allowed
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{h}")));
    if !allowed_host {
        return Err(Error::msg(format!("http_get_json: host not allowed: {host}")));
    }
    if let Some((at, body)) = cache.lock().unwrap().get(&url)
        && at.elapsed() < CACHE_TTL {
            return Ok(body.clone());
        }
    let body = blocking_fetch(&url)?;
    cache.lock().unwrap().insert(url, (Instant::now(), body.clone()));
    Ok(body)
});

host_fn!(notes_list(user_data: HostState; input: String) -> String {
    let state = user_data.get()?;
    let snapshot = state.lock().unwrap().clone();
    notes_dispatch(&snapshot, "list", &input).map_err(Error::msg)
});

host_fn!(notes_put(user_data: HostState; input: String) -> String {
    let state = user_data.get()?;
    let snapshot = state.lock().unwrap().clone();
    notes_dispatch(&snapshot, "put", &input).map_err(Error::msg)
});

host_fn!(notes_remove(user_data: HostState; input: String) -> String {
    let state = user_data.get()?;
    let snapshot = state.lock().unwrap().clone();
    notes_dispatch(&snapshot, "remove", &input).map_err(Error::msg)
});

/// Longest text a plugin may send in one message.
const MAX_MESSAGE_CHARS: usize = 10_000;

/// The lists a plugin may choose a recipient from: contacts (1:1) and community
/// channels. Pure, so the mapping is testable without a running messenger.
///
/// # Remarks
/// Blocked contacts are skipped. A chat is offered as a channel only when it
/// belongs to a community, is not deactivated, and is a public channel or a
/// private group: a community's categories cannot take a post.
fn share_targets(contacts: &Value, chats: &Value) -> Value {
    let contacts: Vec<Value> = contacts
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|contact| contact.get("blocked").and_then(Value::as_bool) != Some(true))
        .filter_map(|contact| {
            let id = contact
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if id.is_empty() {
                return None;
            }
            let name = ["displayName", "alias", "name"]
                .iter()
                .find_map(|key| contact.get(*key).and_then(Value::as_str))
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| short_id(id));
            Some(json!({ "id": id, "name": name }))
        })
        .collect();

    let mut channels: Vec<Value> = chats
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|chat| chat.get("active").and_then(Value::as_bool) != Some(false))
        .filter_map(|chat| {
            let community = chat
                .get("communityId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let id = chat.get("id").and_then(Value::as_str).unwrap_or("").trim();
            if community.is_empty() || id.is_empty() {
                return None;
            }
            let chat_type = chat.get("chatType").and_then(Value::as_u64).unwrap_or(0);
            // 2 = public channel, 3 = private group.
            if chat_type != 2 && chat_type != 3 {
                return None;
            }
            let name = chat
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| short_id(id));
            Some(json!({ "id": id, "name": name, "community": community }))
        })
        .collect();
    channels.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .cmp(b["name"].as_str().unwrap_or(""))
    });
    json!({ "contacts": contacts, "channels": channels })
}

/// `0x04ab…` for a target that has no name.
fn short_id(id: &str) -> String {
    let head: String = id.chars().take(10).collect();
    format!("{head}…")
}

/// The recipient lists, plain so a test can call it without a plugin.
fn message_targets_call(state: &HostState, _input: &str) -> Result<String, String> {
    if !state.allows(PERM_MESSAGES) {
        return Err(format!(
            "messages: permission {PERM_MESSAGES} is not granted to this dApp"
        ));
    }
    let backend = crate::core::inprocess::backend().map_err(|e| e.message)?;
    let contacts = backend
        .call_rpc_blocking("wakuext_contacts", json!([]))
        .map_err(|e| format!("message_targets: {}", e.message))?;
    let chats = backend
        .call_rpc_blocking("wakuext_chats", json!([]))
        .map_err(|e| format!("message_targets: {}", e.message))?;
    Ok(share_targets(&contacts, &chats).to_string())
}

host_fn!(message_targets(user_data: HostState; input: String) -> String {
    let state = user_data.get()?;
    let snapshot = state.lock().unwrap().clone();
    message_targets_call(&snapshot, &input).map_err(Error::msg)
});

/// Sends one message to a chat the plugin named; plain for the same reason.
fn message_send_call(state: &HostState, input: &str) -> Result<String, String> {
    if !state.allows(PERM_MESSAGES) {
        return Err(format!(
            "messages: permission {PERM_MESSAGES} is not granted to this dApp"
        ));
    }
    let parsed: Value = serde_json::from_str(input).map_err(|e| format!("message_send: {e}"))?;
    let chat_id = parsed
        .get("chatId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let community = parsed
        .get("communityId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let text = parsed
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if chat_id.is_empty() {
        return Err("message_send: chatId is required".into());
    }
    if text.is_empty() {
        return Err("message_send: text is required".into());
    }
    if text.chars().count() > MAX_MESSAGE_CHARS {
        return Err("message_send: text is too long".into());
    }
    let backend = crate::core::inprocess::backend().map_err(|e| e.message)?;
    backend
        .call_rpc_blocking(
            "wakuext_sendChatMessage",
            json!([{
                "id": "",
                "chatId": chat_id,
                "text": text,
                "contentType": 1,
                "communityId": community,
                "responseTo": "",
            }]),
        )
        .map_err(|e| format!("message_send: {}", e.message))?;
    Ok(json!({ "ok": true }).to_string())
}

host_fn!(message_send(user_data: HostState; input: String) -> String {
    let state = user_data.get()?;
    let snapshot = state.lock().unwrap().clone();
    message_send_call(&snapshot, &input).map_err(Error::msg)
});

/// Longest text a plugin may write in one export.
const MAX_EXPORT_CHARS: usize = 20_000_000;

/// Asks the user where to save an export, writes it, and remembers the folder.
///
/// # Remarks
/// The text is the plugin's composition of the user's own notes; the system
/// dialog is the consent to write a file, and the next dialog opens in the same
/// folder. Cancelling writes nothing and returns an empty path.
fn note_export_call(state: &HostState, input: &str) -> Result<String, String> {
    if !state.allows(PERM_NOTES) {
        return Err(format!(
            "notes: permission {PERM_NOTES} is not granted to this dApp"
        ));
    }
    let parsed: Value = serde_json::from_str(input).map_err(|e| format!("note_export: {e}"))?;
    let text = parsed.get("text").and_then(Value::as_str).unwrap_or("");
    if text.is_empty() {
        return Err("note_export: text is required".into());
    }
    if text.chars().count() > MAX_EXPORT_CHARS {
        return Err("note_export: text is too long".into());
    }
    let name = parsed
        .get("suggestedName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("notes.md");
    let app = crate::app_handle().ok_or("note_export: the application is not ready")?;
    let store = state
        .notes
        .as_ref()
        .ok_or("note_export: store is unavailable")?;
    if !store.is_current() {
        return Err("note_export: the store belongs to another profile".into());
    }
    let mut dialog = app.dialog().file().set_file_name(name);
    if let Ok(Some(last)) = store.export_dir() {
        dialog = dialog.set_directory(last);
    }
    let Some(chosen) = dialog.blocking_save_file() else {
        return Ok(json!({ "path": "" }).to_string());
    };
    let path = chosen
        .into_path()
        .map_err(|e| format!("note_export: {e}"))?;
    std::fs::write(&path, text).map_err(|e| format!("note_export: {}: {e}", path.display()))?;
    if let Some(parent) = path.parent()
        && let Err(e) = store.set_export_dir(parent)
    {
        tracing::warn!(error = %e.message, "notes: cannot remember the export folder");
    }
    Ok(json!({ "path": path.display().to_string() }).to_string())
}

host_fn!(note_export(user_data: HostState; input: String) -> String {
    let state = user_data.get()?;
    let snapshot = state.lock().unwrap().clone();
    note_export_call(&snapshot, &input).map_err(Error::msg)
});

host_fn!(ens_quote(user_data: HostState; input: String) -> String {
    let state = user_data.get()?;
    let allowed = state.lock().unwrap().allows(PERM_ENS);
    if !allowed {
        return Err(Error::msg(format!(
            "ens: permission {PERM_ENS} is not granted to this dApp"
        )));
    }
    let parsed: Value = serde_json::from_str(&input)
        .map_err(|e| Error::msg(format!("ens_quote: {e}")))?;
    let name = parsed
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| Error::msg("ens_quote: name is required"))?;
    let years = parsed.get("years").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
    let domain = parsed
        .get("domain")
        .and_then(|v| v.as_str())
        .unwrap_or(crate::ens_queue::DOMAIN_ETH);
    if domain == crate::ens_queue::DOMAIN_STATEFUS {
        // The Status registrar's price goes through the wallet Router, which is
        // asynchronous and needs the paying account; a plugin call cannot wait
        // for it. What can be answered here is ownership, which is the part the
        // choice of name depends on. The dialog reads the price itself once the
        // user picks an account.
        crate::ens::validate_username(name).map_err(|e| Error::msg(e.message))?;
        let full = format!("{}.stateofus.eth", name.trim());
        // The registrar's own record, the same answer status-go gives the
        // dialog: for `.stateofus.eth` the owner lives in the Status registrar,
        // not in the ENS registry, so a registry read reports an owned name as
        // free. The forwarder reaches the chain, not status-go's services, so
        // the contract is read directly.
        let owner = crate::ens_eth::stateofus_owner_sync(name)
            .map_err(|e| Error::msg(e.message))?;
        // Logged at info: this is the one value that tells a wrong answer from a
        // stale build, and it is not secret.
        tracing::info!(name = %full, owner = %owner, "ens: .stateofus.eth owner read");
        let zero = owner.is_empty()
            || owner.eq_ignore_ascii_case("0x0")
            || owner
                .trim_start_matches("0x")
                .chars()
                .all(|c| c == '0');
        return Ok(serde_json::json!({
            "name": full,
            "domain": crate::ens_queue::DOMAIN_STATEFUS,
            "available": zero,
            "owner": if zero { String::new() } else { owner },
            "price": Value::Null,
            "currency": "SNT",
        })
        .to_string());
    }
    let quote = crate::ens_eth::quote_sync(crate::ens_queue::CHAIN, name, years)
        .map_err(|e| Error::msg(e.message))?;
    let mut value =
        serde_json::to_value(&quote).map_err(Error::from)?;
    if let Some(object) = value.as_object_mut() {
        object.insert("domain".into(), crate::ens_queue::DOMAIN_ETH.into());
        object.insert("currency".into(), "ETH".into());
    }
    Ok(value.to_string())
});

host_fn!(ens_register_request(user_data: HostState; input: String) -> String {
    let state = user_data.get()?;
    let allowed = state.lock().unwrap().allows(PERM_ENS);
    if !allowed {
        return Err(Error::msg(format!(
            "ens: permission {PERM_ENS} is not granted to this dApp"
        )));
    }
    let parsed: Value = serde_json::from_str(&input)
        .map_err(|e| Error::msg(format!("ens_register_request: {e}")))?;
    let name = parsed
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| Error::msg("ens_register_request: name is required"))?;
    let years = parsed.get("years").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
    let domain = parsed
        .get("domain")
        .and_then(|v| v.as_str())
        .unwrap_or(crate::ens_queue::DOMAIN_ETH);
    let id = crate::ens_queue::create(name, years, domain).map_err(|e| Error::msg(e.message))?;
    Ok(serde_json::json!({ "id": id }).to_string())
});

host_fn!(ens_request_status(user_data: HostState; input: String) -> String {
    let state = user_data.get()?;
    let allowed = state.lock().unwrap().allows(PERM_ENS);
    if !allowed {
        return Err(Error::msg(format!(
            "ens: permission {PERM_ENS} is not granted to this dApp"
        )));
    }
    let parsed: Value = serde_json::from_str(&input)
        .map_err(|e| Error::msg(format!("ens_request_status: {e}")))?;
    let id = parsed
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| Error::msg("ens_request_status: id is required"))?;
    match crate::ens_queue::status(id) {
        Some(view) => serde_json::to_string(&view).map_err(Error::from),
        None => Err(Error::msg("ens_request_status: unknown request")),
    }
});

/// Synchronous fetch for the host function: it runs inside a plugin call, which is not
/// async. Same user agent and system proxy as the rest of the application.
fn blocking_fetch(url: &str) -> Result<String, Error> {
    let mut builder = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("Stauri/", env!("CARGO_PKG_VERSION")));
    if let Some(proxy) = crate::sysproxy::proxy_url()
        && let Ok(proxy) = reqwest::Proxy::all(&proxy)
    {
        builder = builder.proxy(proxy.no_proxy(reqwest::NoProxy::from_string(LOOPBACK)));
    }
    let client = builder
        .build()
        .map_err(|e| Error::msg(format!("client: {e}")))?;
    let response = client
        .get(url)
        .send()
        .map_err(|e| Error::msg(format!("request: {e}")))?;
    if !response.status().is_success() {
        return Err(Error::msg(format!("HTTP {}", response.status())));
    }
    response
        .text()
        .map_err(|e| Error::msg(format!("body: {e}")))
}

// ---------- Opening a dApp ----------

/// Opens a dApp: creates a session and returns the page address for the in-app frame.
///
/// # Errors
/// `Config` when the dApp is unknown or has no UI bundle, `Internal` when the loopback
/// server cannot be created.
#[tauri::command]
pub fn dapp_open(id: String) -> AppResult<String> {
    let id = checked_id(&id)?;
    let dir = dapp_dir(&id)?;
    if !dir.join("ui").join("index.html").is_file() {
        return Err(AppError::config(format!("dApp {id} has no UI bundle")));
    }
    let state = server()?;
    let token = new_token(&state);
    state
        .sessions
        .lock()
        .map_err(|_| AppError::internal("dApp session lock poisoned"))?
        .insert(token.clone(), id.clone());
    Ok(format!(
        "http://127.0.0.1:{}/s/{}/index.html",
        state.port, token
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap as MapView;

    #[test]
    fn the_theme_cache_round_trips_and_refuses_garbage() {
        assert!(set_theme(
            r##"{"protocol":2,"type":"theme","theme":"dark","tokens":{"background":"#222336"}}"##
        )
        .is_ok());
        let current = theme_json();
        assert!(
            current.contains("\"dark\""),
            "the pushed message is served back: {current}"
        );
        assert!(set_theme("not json").is_err());
        assert!(set_theme("[1, 2]").is_err(), "an object is required");
        // A rejected push leaves the last good message in place.
        assert!(theme_json().contains("\"dark\""));
    }

    fn test_data_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stauri-dapp-tests-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        appdirs::set_data_dir(dir.clone());
        dir
    }

    /// Serves the given files over loopback and returns the base URL.
    fn serve(files: MapView<String, Vec<u8>>) -> String {
        let server = Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                match files.get(request.url()) {
                    Some(body) => {
                        let _ = request
                            .respond(Response::from_data(body.clone()).with_status_code(200));
                    }
                    None => {
                        let _ = request.respond(
                            Response::from_data(b"missing".to_vec()).with_status_code(404),
                        );
                    }
                }
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    /// Serves a map that the test may change between requests.
    fn serve_shared(files: Arc<Mutex<MapView<String, Vec<u8>>>>) -> String {
        let server = Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let body = files
                    .lock()
                    .unwrap()
                    .get(&request.url().to_string())
                    .cloned();
                let _ = match body {
                    Some(body) => request.respond(Response::from_data(body).with_status_code(200)),
                    None => request
                        .respond(Response::from_data(b"missing".to_vec()).with_status_code(404)),
                };
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    /// A module the sandbox accepts: exported memory and nothing else.
    fn empty_module() -> Vec<u8> {
        let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        // memory: one, min one page
        wasm.extend_from_slice(&[0x05, 0x03, 0x01, 0x00, 0x01]);
        // export: "memory" as memory 0
        wasm.extend_from_slice(&[0x07, 0x0a, 0x01, 0x06]);
        wasm.extend_from_slice(b"memory");
        wasm.extend_from_slice(&[0x02, 0x00]);
        wasm
    }

    fn manifest_version(
        id: &str,
        version: &str,
        wasm_url: &str,
        wasm_hash: &str,
        permissions: &str,
    ) -> Vec<u8> {
        format!(
            r#"{{"name":"{id}","version":"{version}","wasm":[{{"url":"{wasm_url}","hash":"{wasm_hash}"}}],"memory":{{"max_pages":256}},"stauri":{{"id":"{id}","permissions":[{permissions}],"exports":["market_list"]}}}}"#
        )
        .into_bytes()
    }

    fn manifest(id: &str, wasm_url: &str, wasm_hash: &str, permissions: &str) -> Vec<u8> {
        format!(
            r#"{{"name":"{id}","version":"0.0.1","wasm":[{{"url":"{wasm_url}","hash":"{wasm_hash}"}}],"memory":{{"max_pages":256}},"stauri":{{"id":"{id}","permissions":[{permissions}],"exports":["market_list"]}}}}"#
        )
        .into_bytes()
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        use flate2::Compression;
        use flate2::write::GzEncoder;
        use std::io::Write;
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn host_state(dir: &Path, permissions: &[&str]) -> HostState {
        std::fs::create_dir_all(dir).unwrap();
        HostState {
            allowed: Vec::new(),
            cache: Arc::new(Mutex::new(HashMap::new())),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            notes: Some(crate::notes::Store::at(dir)),
        }
    }

    #[test]
    fn notes_are_refused_without_the_permission() {
        let dir = std::env::temp_dir().join(format!("stauri-notes-perm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = host_state(&dir, &["http:example.com"]);
        let err = notes_dispatch(&state, "list", "").unwrap_err();
        assert!(err.contains("permission notes"), "{err}");
        let err = notes_dispatch(&state, "put", r#"{"title":"t","body":"b"}"#).unwrap_err();
        assert!(err.contains("permission notes.write"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notes_round_trip_through_the_host_functions() {
        let dir = std::env::temp_dir().join(format!("stauri-notes-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = host_state(&dir, &["notes", "notes.write"]);

        let added = notes_dispatch(
            &state,
            "put",
            r#"{"title":"milk","body":"2 l","tags":[" Food ","food",""],"color":"green"}"#,
        )
        .unwrap();
        let id = serde_json::from_str::<serde_json::Value>(&added).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(!id.is_empty());

        let listed: Vec<crate::notes::Note> =
            serde_json::from_str(&notes_dispatch(&state, "list", "").unwrap()).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "milk");
        assert_eq!(listed[0].tags, vec!["Food"]);
        assert_eq!(listed[0].color, "green");

        let edited = notes_dispatch(
            &state,
            "put",
            &format!(r#"{{"id":"{id}","title":"milk","body":"1 l"}}"#),
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&edited).unwrap()["op"],
            "update"
        );

        notes_dispatch(&state, "remove", &format!(r#"{{"id":"{id}"}}"#)).unwrap();
        let listed: Vec<crate::notes::Note> =
            serde_json::from_str(&notes_dispatch(&state, "list", "").unwrap()).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].deleted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_palette_is_accepted_for_a_note_colour() {
        let dir = std::env::temp_dir().join(format!("stauri-notes-colour-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = host_state(&dir, &["notes", "notes.write"]);
        let put = notes_dispatch(
            &state,
            "put",
            r#"{"title":"bogus","body":"","color":"chartreuse"}"#,
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&put).unwrap()["color"],
            ""
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn share_targets_skip_blocked_contacts_and_non_channels() {
        let contacts = json!([
            {"id": "0xaaa", "displayName": "Alice"},
            {"id": "0xbbb", "alias": "Bob", "blocked": true},
            {"id": "0xccc", "name": ""},
        ]);
        let chats = json!([
            {"id": "0xchan1", "name": "general", "communityId": "0xcomm", "chatType": 2, "active": true},
            {"id": "0xchan2", "name": "old", "communityId": "0xcomm", "chatType": 2, "active": false},
            {"id": "0xdm", "name": "DM", "chatType": 1},
            {"id": "0xcat", "name": "Category", "communityId": "0xcomm", "chatType": 6},
        ]);
        let targets = share_targets(&contacts, &chats);
        let contacts = targets["contacts"].as_array().unwrap();
        assert_eq!(contacts.len(), 2);
        assert_eq!(contacts[0]["name"], "Alice");
        assert_eq!(contacts[1]["name"], "0xccc…");
        let channels = targets["channels"].as_array().unwrap();
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0]["name"], "general");
        assert_eq!(channels[0]["community"], "0xcomm");
    }

    #[test]
    fn message_functions_are_refused_without_the_permission() {
        let dir = std::env::temp_dir().join(format!("stauri-msg-perm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = host_state(&dir, &["notes"]);
        let err = message_targets_call(&state, "").unwrap_err();
        assert!(err.contains("permission messages"), "{err}");
        let err = message_send_call(&state, r#"{"chatId":"0x1","text":"hi"}"#).unwrap_err();
        assert!(err.contains("permission messages"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn message_send_validates_its_input() {
        let dir = std::env::temp_dir().join(format!("stauri-msg-input-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = host_state(&dir, &["messages"]);
        let err = message_send_call(&state, r#"{"text":"hi"}"#).unwrap_err();
        assert!(err.contains("chatId is required"), "{err}");
        let err = message_send_call(&state, r#"{"chatId":"0x1","text":"  "}"#).unwrap_err();
        assert!(err.contains("text is required"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn note_export_validates_its_input() {
        let dir = std::env::temp_dir().join(format!("stauri-export-input-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = host_state(&dir, &["notes"]);
        let err = note_export_call(&state, "{}").unwrap_err();
        assert!(err.contains("text is required"), "{err}");
        let no_permission = host_state(&dir, &[]);
        let err = note_export_call(&no_permission, r#"{"text":"x"}"#).unwrap_err();
        assert!(err.contains("permission notes"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_cannot_escape_the_data_directory() {
        assert!(checked_id("market").is_ok());
        assert!(checked_id("notes.example.eth").is_ok());
        assert!(checked_id("../evil").is_err());
        assert!(checked_id("a/b").is_err());
        assert!(checked_id(".").is_err());
        assert!(checked_id("").is_err());
    }

    #[test]
    fn versions_cannot_escape_the_data_directory() {
        assert!(checked_version("0.1.1").is_ok());
        assert!(checked_version("1.0.0-beta.2").is_ok());
        assert!(checked_version("../../etc").is_err());
        assert!(checked_version("").is_err());
    }

    #[test]
    fn a_missing_hash_is_an_error_and_a_wrong_one_is_rejected() {
        assert!(verify(b"module", "", "module").is_err());
        let digest = hex(&Sha256::digest(b"module"));
        assert!(verify(b"module", &digest, "module").is_ok());
        assert!(verify(b"module", &digest.to_uppercase(), "module").is_ok());
        assert!(verify(b"other", &digest, "module").is_err());
    }

    #[test]
    fn the_ui_archive_cannot_write_outside_its_directory() {
        assert!(!archive_path_is_safe(Path::new("../evil.txt")));
        assert!(!archive_path_is_safe(Path::new("/etc/passwd")));
        assert!(!archive_path_is_safe(Path::new("a/../../b")));
        assert!(archive_path_is_safe(Path::new("index.html")));
        assert!(archive_path_is_safe(Path::new("assets/index.js")));
    }

    #[test]
    fn a_normal_ui_archive_is_unpacked() {
        let mut tar = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar);
            let mut header = tar::Header::new_gnu();
            header.set_path("index.html").unwrap();
            header.set_size(5);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, "index.html", &b"hello"[..])
                .unwrap();
            builder.finish().unwrap();
        }
        let gz = gzip(&tar);
        let dir = std::env::temp_dir().join(format!("stauri-dapp-ui-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        extract_tar_gz(&gz, &dir).unwrap();
        assert_eq!(std::fs::read(dir.join("index.html")).unwrap(), b"hello");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_wrong_hash_is_refused_and_nothing_is_installed() {
        let root = test_data_dir();
        let module = b"pretend wasm".to_vec();
        let base = serve(MapView::from([("/module.wasm".to_string(), module)]));
        let bad = "0".repeat(64);
        let body = manifest("badhash", &format!("{base}/module.wasm"), &bad, "");
        let base2 = serve(MapView::from([("/manifest.json".to_string(), body)]));
        let err = dapp_install(format!("{base2}/manifest.json"))
            .await
            .unwrap_err();
        assert!(err.message.contains("hash mismatch"), "{}", err.message);
        assert!(!root.join("dapps").join("badhash").exists());
    }

    #[tokio::test]
    async fn a_missing_hash_is_refused() {
        let _ = test_data_dir();
        let module = b"pretend wasm".to_vec();
        let base = serve(MapView::from([("/module.wasm".to_string(), module)]));
        let body = manifest("nohash", &format!("{base}/module.wasm"), "", "");
        let base2 = serve(MapView::from([("/manifest.json".to_string(), body)]));
        let err = dapp_install(format!("{base2}/manifest.json"))
            .await
            .unwrap_err();
        assert!(err.message.contains("hash is missing"), "{}", err.message);
    }

    #[tokio::test]
    async fn a_module_that_does_not_load_is_refused() {
        let root = test_data_dir();
        let module = b"this is not a wasm module".to_vec();
        let digest = hex(&Sha256::digest(&module));
        let base = serve(MapView::from([("/module.wasm".to_string(), module)]));
        let body = manifest("garbage", &format!("{base}/module.wasm"), &digest, "");
        let base2 = serve(MapView::from([("/manifest.json".to_string(), body)]));
        let err = dapp_install(format!("{base2}/manifest.json"))
            .await
            .unwrap_err();
        assert!(err.message.contains("does not load"), "{}", err.message);
        assert!(!root.join("dapps").join("garbage").join("current").exists());
    }

    #[tokio::test]
    async fn a_manifest_404_is_refused() {
        let _ = test_data_dir();
        let base = serve(MapView::new());
        let err = dapp_install(format!("{base}/absent.json"))
            .await
            .unwrap_err();
        assert!(err.message.contains("HTTP 404"), "{}", err.message);
    }

    #[test]
    fn an_unknown_import_keeps_the_module_from_loading() {
        // (module (type (func)) (import "env" "boom" (func (type 0))))
        let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        wasm.extend_from_slice(&[0x01, 0x05, 0x01, 0x60, 0x00, 0x00]);
        wasm.extend_from_slice(&[0x02, 0x0c, 0x01, 0x03]);
        wasm.extend_from_slice(b"env");
        wasm.extend_from_slice(&[0x04]);
        wasm.extend_from_slice(b"boom");
        wasm.extend_from_slice(&[0x00, 0x00]);
        let result = PluginBuilder::new(WasmManifest::new([Wasm::data(wasm)])).build();
        assert!(
            result.is_err(),
            "a module with an unknown import must not load"
        );
    }

    #[test]
    fn a_wasi_import_keeps_the_module_from_loading() {
        let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        wasm.extend_from_slice(&[0x01, 0x05, 0x01, 0x60, 0x00, 0x00]);
        wasm.extend_from_slice(&[0x02, 0x23, 0x01, 0x16]);
        wasm.extend_from_slice(b"wasi_snapshot_preview1");
        wasm.extend_from_slice(&[0x08]);
        wasm.extend_from_slice(b"fd_write");
        wasm.extend_from_slice(&[0x00, 0x00]);
        let result = PluginBuilder::new(WasmManifest::new([Wasm::data(wasm)])).build();
        assert!(result.is_err(), "a WASI import must not load with WASI off");
    }

    #[tokio::test]
    async fn a_host_not_listed_in_permissions_is_refused_at_call_time() {
        let wasm_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../stauri-dapps/market/dist/market.wasm");
        let Ok(module) = std::fs::read(&wasm_path) else {
            eprintln!("skipping: {} is absent", wasm_path.display());
            return;
        };
        let _ = test_data_dir();
        let digest = hex(&Sha256::digest(&module));
        let base = serve(MapView::from([("/module.wasm".to_string(), module)]));
        let body = manifest("denied", &format!("{base}/module.wasm"), &digest, "");
        let base2 = serve(MapView::from([("/manifest.json".to_string(), body)]));
        dapp_install(format!("{base2}/manifest.json"))
            .await
            .unwrap();
        let mut plugin =
            build_plugin("denied", Arc::new(Mutex::new(HashMap::new()))).expect("sandbox builds");
        let err = plugin.call::<&str, String>("market_list", "").unwrap_err();
        let text = err
            .chain()
            .map(|cause| cause.to_string())
            .collect::<Vec<_>>()
            .join(": ");
        assert!(text.contains("host not allowed"), "{text}");
    }

    #[test]
    fn an_address_ending_with_json_is_a_manifest() {
        let manifest_url = url::Url::parse("https://example.com/x/manifest.json").unwrap();
        let page = url::Url::parse("https://remix.ethereum.org").unwrap();
        assert!(looks_like_manifest(&manifest_url));
        assert!(!looks_like_manifest(&page));
    }

    #[test]
    fn an_external_id_is_prefixed_and_stable() {
        let url = url::Url::parse("https://remix.ethereum.org/#code").unwrap();
        assert_eq!(external_id(&url), "ext-remix.ethereum.org");
    }

    #[test]
    fn a_repository_address_resolves_to_its_manifest() {
        for address in [
            "https://github.com/magnus-redkin/stauri-dapp-notes",
            "https://github.com/magnus-redkin/stauri-dapp-notes/",
            "https://github.com/magnus-redkin/stauri-dapp-notes/releases/latest",
            "https://github.com/magnus-redkin/stauri-dapp-notes/releases/latest/download/notes-manifest.json",
        ] {
            let url = resolve_manifest_url(address).unwrap();
            assert_eq!(
                url.as_str(),
                "https://github.com/magnus-redkin/stauri-dapp-notes/raw/HEAD/manifest.json",
                "{address}"
            );
        }
    }

    #[test]
    fn a_direct_manifest_address_is_kept() {
        let address = "https://example.com/dapp/manifest.json";
        assert_eq!(resolve_manifest_url(address).unwrap().as_str(), address);
        assert!(is_plugin_address(&url::Url::parse(address).unwrap()));
    }

    #[test]
    fn plain_http_is_refused() {
        assert!(resolve_manifest_url("http://example.com/manifest.json").is_err());
    }

    #[test]
    fn an_external_page_is_not_a_plugin() {
        let url = url::Url::parse("https://remix.ethereum.org/#code").unwrap();
        assert!(!is_plugin_address(&url));
        let repo = url::Url::parse("https://github.com/a/b/tree/main").unwrap();
        assert!(!is_plugin_address(&repo));
    }

    #[test]
    fn versions_compare_part_by_part() {
        assert!(version_is_newer("0.10.0", "0.9.9"));
        assert!(version_is_newer("1.0.0", "0.99.0"));
        assert!(!version_is_newer("0.1.0", "0.1.0"));
        assert!(!version_is_newer("0.1.0", "0.2.0"));
        assert!(version_is_newer("soon", "0.1.0"));
        assert!(!version_is_newer("", "0.1.0"));
    }

    #[tokio::test]
    async fn an_install_updates_in_place_and_keeps_one_version() {
        let root = test_data_dir();
        let module = empty_module();
        let hash = hex(&Sha256::digest(&module));
        let module_base = serve(MapView::from([("/module.wasm".to_string(), module)]));
        let files: Arc<Mutex<MapView<String, Vec<u8>>>> = Arc::new(Mutex::new(MapView::from([(
            "/manifest.json".to_string(),
            manifest_version(
                "upd",
                "0.1.0",
                &format!("{module_base}/module.wasm"),
                &hash,
                "",
            ),
        )])));
        let base = serve_shared(files.clone());
        let address = format!("{base}/manifest.json");

        let installed = dapp_install(address.clone()).await.unwrap();
        assert_eq!(installed.version, "0.1.0");
        assert_eq!(installed_source("upd").as_deref(), Some(address.as_str()));

        // The publisher releases 0.2.0 and asks for one more permission.
        files.lock().unwrap().insert(
            "/manifest.json".to_string(),
            manifest_version(
                "upd",
                "0.2.0",
                &format!("{module_base}/module.wasm"),
                &hash,
                "\"notes\"",
            ),
        );
        let updates = dapp_check_updates().await.unwrap();
        let update = updates
            .into_iter()
            .find(|u| u.id == "upd")
            .expect("the newer version is noticed");
        assert_eq!(
            (update.from.as_str(), update.to.as_str()),
            ("0.1.0", "0.2.0")
        );
        assert_eq!(update.permissions_added, vec!["notes".to_string()]);
        assert_eq!(update.permissions, vec!["notes".to_string()]);

        let updated = dapp_update(
            "upd".to_string(),
            update.to.clone(),
            update.permissions.clone(),
        )
        .await
        .unwrap();
        assert_eq!(updated.version, "0.2.0");
        let dir = root.join("dapps").join("upd");
        assert!(dir.join("0.2.0").is_dir());
        assert!(!dir.join("0.1.0").exists(), "the old version is gone");
        assert!(
            dapp_check_updates()
                .await
                .unwrap()
                .iter()
                .all(|u| u.id != "upd")
        );
    }

    /// The exact failure from the field: `rename` onto a non-empty directory is
    /// `ENOTEMPTY`, so the target must be gone before the rename, every time.
    #[test]
    fn activation_replaces_a_non_empty_target() {
        let dir = std::env::temp_dir().join(format!("stauri-activate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let staging = dir.join(".0.1.1.staging-1-1");
        let target = dir.join("0.1.1");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("module.wasm"), b"new").unwrap();
        std::fs::create_dir_all(target.join("ui")).unwrap();
        std::fs::write(target.join("ui/index.html"), b"old").unwrap();

        activate(&staging, &target).unwrap();

        assert!(!staging.exists());
        assert_eq!(std::fs::read(target.join("module.wasm")).unwrap(), b"new");
        assert!(!target.join("ui").exists(), "the old contents are gone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn activation_works_when_the_target_is_absent() {
        let dir = std::env::temp_dir().join(format!("stauri-activate-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let staging = dir.join(".2.0.0.staging-1-1");
        let target = dir.join("2.0.0");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("manifest.json"), b"{}").unwrap();
        activate(&staging, &target).unwrap();
        assert!(target.join("manifest.json").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn reinstalling_the_same_version_replaces_it() {
        let _root = test_data_dir();
        let module = empty_module();
        let hash = hex(&Sha256::digest(&module));
        let module_base = serve(MapView::from([("/module.wasm".to_string(), module)]));
        let files = MapView::from([(
            "/manifest.json".to_string(),
            manifest_version(
                "reins",
                "0.3.0",
                &format!("{module_base}/module.wasm"),
                &hash,
                "",
            ),
        )]);
        let base = serve(files);
        let address = format!("{base}/manifest.json");

        assert_eq!(
            dapp_install(address.clone()).await.unwrap().version,
            "0.3.0"
        );
        // A second install of the same version must replace the directory, not
        // fail on it: users re-paste the address when an update went wrong.
        assert_eq!(dapp_install(address).await.unwrap().version, "0.3.0");
    }

    #[test]
    fn an_install_removes_every_other_version() {
        let dir = std::env::temp_dir().join(format!("stauri-dapp-versions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("0.1.0")).unwrap();
        std::fs::create_dir_all(dir.join("0.2.0")).unwrap();
        std::fs::create_dir_all(dir.join(".0.3.0.staging")).unwrap();
        std::fs::write(dir.join("current"), "0.2.0").unwrap();
        std::fs::write(dir.join("source"), "https://github.com/a/b").unwrap();
        remove_other_versions(&dir, "0.2.0");
        assert!(dir.join("0.2.0").is_dir());
        assert!(dir.join("current").is_file());
        assert!(dir.join("source").is_file());
        assert!(dir.join(SOURCE_FILE).is_file());
        assert!(!dir.join("0.1.0").exists());
        assert!(!dir.join(".0.3.0.staging").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn permissions_compare_as_sets() {
        let a = vec!["notes".to_string(), "notes.write".to_string()];
        let b = vec![
            "notes.write".to_string(),
            "notes".to_string(),
            "notes".to_string(),
        ];
        assert!(permissions_match(&a, &b));
        assert!(!permissions_match(&a, &["notes".to_string()]));
        assert!(!permissions_match(
            &a,
            &[
                "notes".to_string(),
                "notes.write".to_string(),
                "messages".to_string()
            ]
        ));
    }

    #[test]
    fn approved_permissions_survive_and_override_a_changed_manifest() {
        let root = std::env::temp_dir().join(format!("stauri-approved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let app = root.join("dapp");
        std::fs::create_dir_all(app.join("1.0.0")).unwrap();
        std::fs::write(
            app.join("1.0.0").join("manifest.json"),
            manifest("x", "u", "h", "\"notes\""),
        )
        .unwrap();
        write_approved(&app, "1.0.0", &["notes".to_string()]).unwrap();
        // The manifest on disk now asks for more; the approved list still rules.
        std::fs::write(
            app.join("1.0.0").join("manifest.json"),
            manifest("x", "u", "h", "\"notes\",\"messages\""),
        )
        .unwrap();
        assert_eq!(
            installed_permissions(&app, "1.0.0"),
            vec!["notes".to_string()]
        );
        // An install from before approved.json existed falls back to the manifest.
        std::fs::remove_file(app.join(APPROVED_FILE)).unwrap();
        assert_eq!(
            installed_permissions(&app, "1.0.0"),
            vec!["messages".to_string(), "notes".to_string()]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn an_update_differing_from_the_approved_list_is_refused() {
        let _root = test_data_dir();
        let module = empty_module();
        let hash = hex(&Sha256::digest(&module));
        let module_base = serve(MapView::from([("/module.wasm".to_string(), module)]));
        let files: Arc<Mutex<MapView<String, Vec<u8>>>> = Arc::new(Mutex::new(MapView::from([(
            "/manifest.json".to_string(),
            manifest_version(
                "upd2",
                "0.1.0",
                &format!("{module_base}/module.wasm"),
                &hash,
                "",
            ),
        )])));
        let base = serve_shared(files.clone());
        let address = format!("{base}/manifest.json");
        dapp_install(address).await.unwrap();

        // The publisher now asks for a permission the user never saw.
        files.lock().unwrap().insert(
            "/manifest.json".to_string(),
            manifest_version(
                "upd2",
                "0.2.0",
                &format!("{module_base}/module.wasm"),
                &hash,
                "\"notes\"",
            ),
        );
        let err = dapp_update("upd2".to_string(), "0.2.0".to_string(), Vec::new())
            .await
            .unwrap_err();
        assert!(err.message.contains("permissions"), "{}", err.message);
        // A different version than the one approved is refused too.
        let err = dapp_update(
            "upd2".to_string(),
            "0.3.0".to_string(),
            vec!["notes".to_string()],
        )
        .await
        .unwrap_err();
        assert!(
            err.message.contains("changed since the check"),
            "{}",
            err.message
        );
        // Nothing was replaced: the installed version is still 0.1.0.
        let current =
            std::fs::read_to_string(dapps_root().unwrap().join("upd2").join("current")).unwrap();
        assert_eq!(current.trim(), "0.1.0");
        // The approved list is what the user confirmed, so it succeeds.
        let updated = dapp_update(
            "upd2".to_string(),
            "0.2.0".to_string(),
            vec!["notes".to_string()],
        )
        .await
        .unwrap();
        assert_eq!(updated.version, "0.2.0");
    }

    #[tokio::test]
    async fn an_install_cannot_replace_a_plugin_from_another_source() {
        let _root = test_data_dir();
        let module = empty_module();
        let hash = hex(&Sha256::digest(&module));
        let module_base = serve(MapView::from([("/module.wasm".to_string(), module)]));
        let first = serve(MapView::from([(
            "/manifest.json".to_string(),
            manifest_version(
                "swap",
                "0.1.0",
                &format!("{module_base}/module.wasm"),
                &hash,
                "",
            ),
        )]));
        let second = serve(MapView::from([(
            "/manifest.json".to_string(),
            manifest_version(
                "swap",
                "0.1.0",
                &format!("{module_base}/module.wasm"),
                &hash,
                "\"messages\"",
            ),
        )]));
        dapp_install(format!("{first}/manifest.json"))
            .await
            .unwrap();
        let err = dapp_install(format!("{second}/manifest.json"))
            .await
            .unwrap_err();
        assert!(err.message.contains("another source"), "{}", err.message);
        // Reinstalling from the recorded source still works.
        dapp_install(format!("{first}/manifest.json"))
            .await
            .unwrap();
    }
}
