//! In-app updater for the Inno Setup distribution.
//!
//! - `check_update` — fetches `latest.json`, compares against the build tag
//!   baked in at compile time, returns metadata only.
//! - `download_and_install_update` — downloads from an allowlisted URL,
//!   verifies SHA-256 (and the minisign signature when the manifest carries
//!   one), launches the Inno installer detached with `/RELAUNCH`, exits.
//!
//! Everything (download, verify, spawn) lives in Rust on purpose: no IPC
//! surface ever accepts a filesystem path or URL from the webview, so a
//! compromised renderer cannot make the app execute an arbitrary file.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// Where the manifest lives (stable "latest" pointer on GitHub Releases).
// NOTE: `releases/latest/download/…` is NOT usable here — this repo only
// publishes prereleases (beta channel) and GitHub's `releases/latest`
// endpoint ignores prereleases entirely (it 404s). The manifest therefore
// lives as a release ASSET and is located through the releases API instead.
const RELEASES_API: &str = "https://api.github.com/repos/ninokiru/BytwCode/releases";
/// Only URLs under this prefix may ever be downloaded & executed.
const DOWNLOAD_PREFIX: &str = "https://github.com/ninokiru/BytwCode/releases/download/";
/// Minisign public key (matches TAURI_SIGNING_PRIVATE_KEY used to sign on CI).
/// Decoded form: "untrusted comment…\nRWQ…\n" — the key body is the 2nd line.
const SIGN_PUBKEY_FILE: &str =
    "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDYwNUU3M0REQjU2REQ2MEIKUldRTDFtMjEzWE5lWUxrRUk4UnlMbGxaT0UzcjJRTkkvZkt5cVlJOHE5RC9HWW9LcFlVZGNCVFAK";

/// Build identity, baked in by build.rs (BYTW_BUILD_TAG / BYTW_BUILD_DATE).
pub const BUILD_TAG: &str = env!("BYTW_BUILD_TAG");
pub const BUILD_DATE: &str = env!("BYTW_BUILD_DATE");
pub const BUILD_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Deserialize)]
struct UpdateManifest {
    version: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    pub_date: String,
    #[serde(default)]
    notes: String,
    platforms: std::collections::BTreeMap<String, UpdatePlatform>,
}

#[derive(Debug, Deserialize)]
struct UpdatePlatform {
    url: String,
    sha256: String,
    #[serde(default)]
    sig: Option<String>,
}

/// What the frontend is allowed to see — metadata only, never paths/URLs to
/// execute.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub available: bool,
    pub current_version: String,
    pub current_tag: String,
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub pub_date: String,
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<UpdateCheck, String> {
    let manifest = fetch_manifest(&app).await?;
    let available = is_newer(&manifest);
    Ok(UpdateCheck {
        available,
        current_version: BUILD_VERSION.to_string(),
        current_tag: BUILD_TAG.to_string(),
        version: manifest.version,
        tag: manifest.tag,
        notes: manifest.notes,
        pub_date: manifest.pub_date,
    })
}

#[tauri::command]
pub async fn download_and_install_update(app: AppHandle) -> Result<(), String> {
    // One install at a time.
    if UPDATING.swap(true, Ordering::SeqCst) {
        return Err("an update download is already in progress".to_string());
    }
    let result = download_and_install_inner(&app).await;
    UPDATING.store(false, Ordering::SeqCst);
    result
}

static UPDATING: AtomicBool = AtomicBool::new(false);

async fn download_and_install_inner(app: &AppHandle) -> Result<(), String> {
    let manifest = fetch_manifest(app).await?;
    if !is_newer(&manifest) {
        return Err("already running the newest version".to_string());
    }
    let tag = if manifest.tag.trim().is_empty() {
        format!("v{}", manifest.version)
    } else {
        manifest.tag.clone()
    };
    let Some(platform) = manifest.platforms.get("windows-x86_64").or_else(|| {
        // tolerate a bare "windows" key for forward compatibility
        manifest.platforms.get("windows")
    }) else {
        return Err("update manifest has no Windows download".to_string());
    };
    if !platform.url.starts_with(DOWNLOAD_PREFIX) {
        return Err("update URL is not on the allowlist — refusing to download".to_string());
    }

    // Fixed destination: %TEMP%\bytwcode-update-<sanitized tag>.exe — the
    // webview never picks the path.
    let safe_tag: String = tag
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' })
        .collect();
    let dest: PathBuf = std::env::temp_dir().join(format!("bytwcode-update-{safe_tag}.exe"));

    // Stream the download with progress events.
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(1800))
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let mut resp = client
        .get(&platform.url)
        .send()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("download failed: HTTP {}", resp.status()));
    }
    let total = resp.content_length();
    let mut file = tokio::fs::File::create(&dest)
        .await
        .map_err(|e| format!("create temp file: {e}"))?;
    use tokio::io::AsyncWriteExt;
    let mut downloaded: u64 = 0;
    let mut last_emitted: u64 = u64::MAX;
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("download interrupted: {e}"))?
    {
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("write temp file: {e}"))?;
        downloaded += chunk.len() as u64;
        // Emit at most once per 1% (or on completion) to avoid event floods.
        if let Some(t) = total {
            if t > 0 {
                let pct = downloaded * 100 / t;
                if pct != last_emitted {
                    last_emitted = pct;
                    app.emit(
                        "update://progress",
                        serde_json::json!({
                            "session": "updater",
                            "downloaded": downloaded,
                            "total": t,
                            "progress": pct,
                        }),
                    )
                    .ok();
                }
            }
        }
    }
    file.flush().await.ok();
    drop(file);

    // Integrity gate 1: SHA-256 must match the manifest exactly.
    let bytes = std::fs::read(&dest).map_err(|e| format!("read temp file: {e}"))?;
    let actual = sha256_hex(&bytes);
    let expected = platform.sha256.trim().to_lowercase();
    if actual != expected {
        let _ = std::fs::remove_file(&dest);
        return Err(format!(
            "installer checksum mismatch (expected {expected}, got {actual}) — download discarded"
        ));
    }

    // Integrity gate 2: minisign signature is REQUIRED. The release pipeline
    // signs every installer (TAURI_SIGNING_PRIVATE_KEY), so a manifest with a
    // missing or empty sig field is not one we produced — refuse the install.
    let sig_b64 = platform
        .sig
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "update manifest carries no signature — refusing to install".to_string())?;
    if let Err(e) = verify_signature(sig_b64, &bytes) {
        let _ = std::fs::remove_file(&dest);
        return Err(format!("installer signature verification failed: {e}"));
    }

    // Launch the Inno installer detached; /RELAUNCH makes it start the app
    // again after replacing files (its own [Run] check reads the switch).
    // The app exits right after so the installer never fights a running exe.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        std::process::Command::new(&dest)
            .args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/CLOSEAPPLICATIONS",
                "/RELAUNCH",
            ])
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| format!("launch installer: {e}"))?;
    }
    #[cfg(not(windows))]
    {
        let _ = &dest;
        return Err("auto-update is only supported on Windows".to_string());
    }

    // Give the installer a moment to take over, then leave the stage.
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        app2.exit(0);
    });
    Ok(())
}

async fn fetch_manifest(app: &AppHandle) -> Result<UpdateManifest, String> {
    // Test/seam: an env override is handy for CI smoke tests but restricted to
    // the same host so it can never become an SSRF gadget.
    let override_url = std::env::var("BYTW_UPDATE_MANIFEST_URL")
        .ok()
        .filter(|u| u.starts_with("https://github.com/ninokiru/BytwCode/"));
    let _ = app; // AppHandle kept for future rate-limit/status plumbing
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("http client: {e}"))?;

    // Direct manifest URL when overridden; otherwise locate the newest
    // release's latest.json asset through the API (prerelease-safe).
    if let Some(url) = override_url {
        return fetch_manifest_at(&client, &url).await;
    }
    let resp = client
        .get(RELEASES_API)
        .query(&[("per_page", "10")])
        .header("User-Agent", format!("BytwCode/{BUILD_VERSION}"))
        .send()
        .await
        .map_err(|e| format!("update check failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("update check failed: HTTP {}", resp.status()));
    }
    let releases: Vec<serde_json::Value> = resp
        .json()
        .await
        .map_err(|e| format!("invalid releases list: {e}"))?;
    let manifest_asset = releases
        .iter()
        .filter(|r| r.get("draft").and_then(|d| d.as_bool()) != Some(true))
        .find_map(|r| {
            r.get("assets")
                .and_then(|a| a.as_array())
                .and_then(|assets| {
                    assets
                        .iter()
                        .find(|a| a.get("name").and_then(|n| n.as_str()) == Some("latest.json"))
                })
                .and_then(|a| a.get("browser_download_url").and_then(|u| u.as_str()).map(String::from))
        })
        .ok_or_else(|| "no release carries a latest.json manifest".to_string())?;
    if !manifest_asset.starts_with("https://github.com/ninokiru/BytwCode/releases/download/") {
        return Err("manifest asset URL is not on the allowlist".to_string());
    }
    fetch_manifest_at(&client, &manifest_asset).await
}

async fn fetch_manifest_at(client: &reqwest::Client, url: &str) -> Result<UpdateManifest, String> {
    let resp = client
        .get(url)
        .header("User-Agent", format!("BytwCode/{BUILD_VERSION}"))
        .send()
        .await
        .map_err(|e| format!("update check failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("update check failed: HTTP {}", resp.status()));
    }
    resp.json::<UpdateManifest>()
        .await
        .map_err(|e| format!("invalid update manifest: {e}"))
}

/// A remote build is newer when its tag differs from ours AND either its
/// semver is greater or its publish date is newer than our build date. The
/// tag inequality keeps two same-semver betas (B211226-1 → B211226-2)
/// updating correctly.
fn is_newer(manifest: &UpdateManifest) -> bool {
    if manifest.tag.trim().is_empty() {
        return false;
    }
    if manifest.tag == BUILD_TAG {
        return false;
    }
    semver_gt(&manifest.version, BUILD_VERSION)
        || pub_date_gt(&manifest.pub_date, BUILD_DATE)
}

fn semver_gt(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let core = s.split(['-', '+']).next().unwrap_or("0");
        let mut it = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
        )
    };
    parse(a) > parse(b)
}

fn pub_date_gt(remote: &str, local: &str) -> bool {
    let parse = |s: &str| -> i64 {
        chrono::DateTime::parse_from_rfc3339(s)
            .map(|d| d.timestamp())
            .unwrap_or(0)
    };
    let (r, l) = (parse(remote), parse(local));
    r > 0 && l > 0 && r > l
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    let out = h.finalize();
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// minisign verification: the manifest `sig` field is base64 of the `.sig`
/// file, and Tauri's signer writes the `.sig` file itself as base64 of the
/// minisign box — so the box may be wrapped in one (or more) base64 layers.
/// Peel until we see the "untrusted comment" header of the actual box.
fn peel_to_signature_box(sig_b64: &str) -> Result<String, String> {
    let mut text = String::from_utf8(
        base64_decode(sig_b64).ok_or_else(|| "signature is not valid base64".to_string())?,
    )
    .map_err(|_| "signature content is not UTF-8".to_string())?;
    for _ in 0..3 {
        if text.trim_start().starts_with("untrusted comment") {
            return Ok(text);
        }
        let next = base64_decode(text.trim()).and_then(|b| String::from_utf8(b).ok());
        match next {
            Some(t) => text = t,
            None => break,
        }
    }
    Ok(text)
}

fn verify_signature(sig_b64: &str, file_bytes: &[u8]) -> Result<(), String> {
    use minisign_verify::{PublicKey, Signature};
    let sig_text = peel_to_signature_box(sig_b64)?;
    let key_text = String::from_utf8(
        base64_decode(SIGN_PUBKEY_FILE).ok_or_else(|| "embedded pubkey corrupt".to_string())?,
    )
    .map_err(|_| "embedded pubkey corrupt".to_string())?;
    let pk = PublicKey::decode(&key_text).map_err(|e| format!("pubkey parse: {e}"))?;
    let sig = Signature::decode(&sig_text).map_err(|e| format!("signature parse: {e}"))?;
    // allow_legacy=true: Tauri's minisign signer produces direct (non-prehashed)
    // signatures, which this crate classifies as the legacy algorithm.
    pk.verify(file_bytes, &sig, true)
        .map_err(|e| format!("minisign: {e}"))
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .ok()
}
