//! Self-updater backend (`PD7(b)`): manifest fetch, minisign verification against the pinned
//! release key (`6D71B010A2A7E3D1`), safe tarball extraction, and atomic `/Applications` swap.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Once;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flate2::read::GzDecoder;
use gpui::{App, Global};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;
use tar::Archive;
use vile_app_core::update::{
    CHECK_TIMEOUT_MS, UNSUPPORTED_REASON, UpdatePhase, UpdaterStatus, bundle_support_reason,
};

/// Pinned minisign public key matching `app/src-tauri/tauri.conf.json`.
pub const PUBKEY_B64: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDZENzFCMDEwQTJBN0UzRDEKUldUUjQ2ZWlFTEJ4YlI1ZVlJejQyaEU5anp4NjgyRXpVQ1BueENkbUJkZjlXTUplSlJJcmtNa24K";
/// Expected minisign key ID prefix.
pub const EXPECTED_KEY_ID: &str = "6D71B010A2A7E3D1";
/// Release manifest URL.
pub const LATEST_JSON_URL: &str =
    "https://github.com/jemcorr/vile/releases/latest/download/latest.json";

/// Release manifest schema (`latest.json`).
#[derive(Debug, Clone, Deserialize)]
pub struct LatestManifest {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
    pub platforms: HashMap<String, PlatformArtifact>,
}

/// Platform-specific release archive + minisign signature.
#[derive(Debug, Clone, Deserialize)]
pub struct PlatformArtifact {
    pub signature: String,
    pub url: String,
}

/// Verified update payload staged on disk waiting for restart.
#[derive(Debug, Clone)]
pub struct StagedUpdate {
    pub version: String,
    pub staging_dir: PathBuf,
    pub payload_path: PathBuf,
}

/// Live updater state stored as a GPUI [`Global`] so menus and palette reflect real status.
#[derive(Default)]
pub struct UpdaterGlobal {
    pub support_reason: Option<&'static str>,
    pub phase: UpdatePhase,
    pub ready: Option<StagedUpdate>,
    pub announced_version: Option<String>,
}

impl Global for UpdaterGlobal {}

impl UpdaterGlobal {
    pub fn status(&self, auto_checks: bool, writing: bool) -> UpdaterStatus {
        UpdaterStatus {
            support_reason: self.support_reason,
            phase: self.phase,
            ready: self.ready.is_some(),
            auto_checks,
            writing,
        }
    }
}

/// Reads the current [`UpdaterStatus`] from `cx`, defaulting cleanly when [`UpdaterGlobal`] has not
/// been initialized (for example in minimal widget tests).
pub fn current_status(auto_checks: bool, writing: bool, cx: &App) -> UpdaterStatus {
    cx.try_global::<UpdaterGlobal>()
        .map(|g| g.status(auto_checks, writing))
        .unwrap_or(UpdaterStatus {
            support_reason: None,
            phase: UpdatePhase::Idle,
            ready: false,
            auto_checks,
            writing,
        })
}

/// Checks whether the running binary can apply self-updates.
pub fn current_support() -> Result<(), &'static str> {
    let exe = std::env::current_exe().ok();
    let has_appimage = std::env::var_os("APPIMAGE").is_some_and(|v| !v.is_empty());
    bundle_support_reason(
        cfg!(debug_assertions),
        std::env::consts::OS,
        exe.as_deref(),
        has_appimage,
    )
}

/// Ensures the `rustls` ring crypto provider is registered before any HTTPS request.
fn install_tls_provider() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Decodes and verifies the embedded minisign public key (`EXPECTED_KEY_ID`).
pub fn decode_public_key() -> Result<PublicKey, String> {
    let raw = BASE64
        .decode(PUBKEY_B64.trim())
        .map_err(|e| format!("Invalid public key base64: {e}"))?;
    let text = String::from_utf8(raw).map_err(|e| format!("Invalid public key UTF-8: {e}"))?;
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let comment = lines
        .next()
        .ok_or_else(|| "Public key missing comment line".to_string())?;
    if !comment.contains(EXPECTED_KEY_ID) {
        return Err(format!("Unexpected minisign key id in comment: {comment}"));
    }
    let key_line = lines
        .next()
        .ok_or_else(|| "Public key missing key material line".to_string())?;
    PublicKey::from_base64(key_line).map_err(|e| format!("Invalid minisign public key: {e}"))
}

/// Parses either a raw two/four-line minisign signature or a base64-wrapped minisign signature.
pub fn parse_signature(raw: &str) -> Result<Signature, String> {
    let trimmed = raw.trim();
    if let Ok(sig) = Signature::decode(trimmed) {
        return Ok(sig);
    }
    let decoded = BASE64
        .decode(trimmed)
        .map_err(|e| format!("Invalid signature encoding: {e}"))?;
    let utf8 = String::from_utf8(decoded).map_err(|e| format!("Signature is not UTF-8: {e}"))?;
    Signature::decode(utf8.trim()).map_err(|e| format!("Invalid minisign signature: {e}"))
}

/// Parses a semantic version string, stripping a leading `v` if present.
pub fn parse_version(raw: &str) -> Result<Version, String> {
    let clean = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    Version::parse(clean).map_err(|e| format!("Invalid version {raw:?}: {e}"))
}

/// Verifies that `candidate_version > current_version`, checks the minisign signature over
/// `archive` using the pinned public key, and checks any version marker in `trusted_comment`.
pub fn verify_archive_and_version(
    archive: &[u8],
    signature_raw: &str,
    candidate_version: &str,
    current_version: &str,
) -> Result<Version, String> {
    let candidate = parse_version(candidate_version)?;
    let current = parse_version(current_version)?;
    if candidate <= current {
        return Err(format!(
            "Update version {candidate} is not newer than installed {current}"
        ));
    }
    let pk = decode_public_key()?;
    let sig = parse_signature(signature_raw)?;
    pk.verify(archive, &sig, false)
        .map_err(|e| format!("Update signature verification failed: {e}"))?;

    let comment = sig.trusted_comment();
    if let Some(rest) = comment.split("version:").nth(1) {
        let tagged = rest.split_whitespace().next().unwrap_or("");
        if !tagged.is_empty() && parse_version(tagged)? != candidate {
            return Err(format!(
                "Signed trusted comment version {tagged} does not match manifest {candidate}"
            ));
        }
    }
    Ok(candidate)
}

/// Platform keys matching Tauri updater manifests (`darwin-*` or `macos-*`).
fn platform_keys() -> &'static [&'static str] {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => &["darwin-aarch64", "macos-aarch64"],
        ("macos", "x86_64") => &["darwin-x86_64", "macos-x86_64"],
        ("linux", "x86_64") => &["linux-x86_64"],
        ("linux", "aarch64") => &["linux-aarch64"],
        ("windows", "x86_64") => &["windows-x86_64"],
        _ => &[],
    }
}

/// Safely unpacks a `.tar.gz` update payload into `staging_dir` and returns the `.app` directory.
pub fn extract_app_bundle(targz_bytes: &[u8], staging_dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(staging_dir).map_err(|e| format!("Create staging dir: {e}"))?;
    let gz = GzDecoder::new(targz_bytes);
    let mut archive = Archive::new(gz);
    let entries = archive
        .entries()
        .map_err(|e| format!("Read update archive entries: {e}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("Corrupt update archive entry: {e}"))?;
        let rel = entry
            .path()
            .map_err(|e| format!("Invalid archive entry path: {e}"))?
            .to_path_buf();
        if rel.is_absolute()
            || rel.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(format!(
                "Unsafe archive entry path rejected: {}",
                rel.display()
            ));
        }
        let kind = entry.header().entry_type();
        if (kind.is_symlink() || kind.is_hard_link())
            && let Ok(Some(target)) = entry.link_name()
            && (target.is_absolute()
                || target
                    .components()
                    .any(|c| matches!(c, Component::ParentDir)))
        {
            return Err(format!(
                "Unsafe archive link target rejected: {}",
                target.display()
            ));
        }
        let dest = staging_dir.join(&rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Create parent dir: {e}"))?;
        }
        if !entry
            .unpack_in(staging_dir)
            .map_err(|e| format!("Unpack archive entry {}: {e}", rel.display()))?
        {
            return Err(format!(
                "Archive entry escaped staging directory: {}",
                rel.display()
            ));
        }
    }

    find_app_bundle(staging_dir)
        .ok_or_else(|| "Update archive did not contain an .app bundle".to_string())
}

fn find_app_bundle(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.extension().and_then(|e| e.to_str()) == Some("app") {
            return Some(p);
        }
    }
    None
}

/// Atomically replaces `target_app` with `staged_app` inside the same parent directory using a
/// rollback backup on rename failure.
pub fn swap_app_bundle(staged_app: &Path, target_app: &Path) -> Result<(), String> {
    if !staged_app.is_dir() {
        return Err(format!(
            "Staged bundle is not a directory: {}",
            staged_app.display()
        ));
    }
    let parent = target_app
        .parent()
        .ok_or_else(|| format!("Target bundle missing parent dir: {}", target_app.display()))?;
    let backup = parent.join(format!(
        ".{}.old.{}",
        target_app
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("vile.app"),
        std::process::id()
    ));
    if backup.exists() {
        std::fs::remove_dir_all(&backup)
            .map_err(|e| format!("Clear old backup {}: {e}", backup.display()))?;
    }
    let had_target = target_app.exists();
    if had_target {
        std::fs::rename(target_app, &backup)
            .map_err(|e| format!("Move existing app aside: {e}"))?;
    }
    if let Err(e) = std::fs::rename(staged_app, target_app) {
        if had_target {
            let _ = std::fs::rename(&backup, target_app);
        }
        return Err(format!("Install new app bundle: {e}"));
    }
    if had_target {
        let _ = std::fs::remove_dir_all(&backup);
    }
    Ok(())
}

/// Resolves the installed `/Applications/*.app` directory from the running executable path.
pub fn installed_app_bundle(exe: &Path) -> Result<PathBuf, &'static str> {
    let app = exe
        .ancestors()
        .find(|p| {
            p.extension().and_then(|e| e.to_str()) == Some("app")
                && p.parent() == Some(Path::new("/Applications"))
        })
        .ok_or(UNSUPPORTED_REASON)?;
    Ok(app.to_path_buf())
}

/// Checks `LATEST_JSON_URL`, downloads and verifies any newer signed release for this platform,
/// and returns [`StagedUpdate`] when a newer build is ready to install.
pub fn check_and_stage_update(current_version: &str) -> Result<Option<StagedUpdate>, String> {
    install_tls_provider();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Start update HTTP runtime: {e}"))?;

    rt.block_on(async move {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(CHECK_TIMEOUT_MS))
            .user_agent(concat!("vile/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("Create HTTP client: {e}"))?;

        let manifest: LatestManifest = client
            .get(LATEST_JSON_URL)
            .send()
            .await
            .map_err(|e| format!("Fetch release manifest: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Release manifest status: {e}"))?
            .json()
            .await
            .map_err(|e| format!("Parse release manifest: {e}"))?;

        let candidate = parse_version(&manifest.version)?;
        let current = parse_version(current_version)?;
        if candidate <= current {
            return Ok(None);
        }

        let artifact = platform_keys()
            .iter()
            .find_map(|key| manifest.platforms.get(*key))
            .ok_or_else(|| {
                format!(
                    "Release {} does not provide an artifact for {}-{}",
                    manifest.version,
                    std::env::consts::OS,
                    std::env::consts::ARCH
                )
            })?;

        let archive = client
            .get(&artifact.url)
            .send()
            .await
            .map_err(|e| format!("Download update archive: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Download update status: {e}"))?
            .bytes()
            .await
            .map_err(|e| format!("Read update bytes: {e}"))?;

        verify_archive_and_version(
            &archive,
            &artifact.signature,
            &manifest.version,
            current_version,
        )?;

        let staging_dir =
            std::env::temp_dir().join(format!("vile-update-{}-{}", candidate, std::process::id()));
        let _ = std::fs::remove_dir_all(&staging_dir);
        let payload_path = if cfg!(target_os = "macos") {
            extract_app_bundle(&archive, &staging_dir)?
        } else {
            std::fs::create_dir_all(&staging_dir)
                .map_err(|e| format!("Create staging dir: {e}"))?;
            let out = staging_dir.join("vile-update.bin");
            let mut f = std::fs::File::create(&out).map_err(|e| format!("Write update: {e}"))?;
            std::io::Write::write_all(&mut f, &archive)
                .map_err(|e| format!("Flush update: {e}"))?;
            out
        };

        // Sanity read check ensures the staged payload is present before we advertise readiness.
        let _ =
            std::fs::metadata(&payload_path).map_err(|e| format!("Missing staged payload: {e}"))?;

        Ok(Some(StagedUpdate {
            version: candidate.to_string(),
            staging_dir,
            payload_path,
        }))
    })
}

/// Applies a verified [`StagedUpdate`] and returns the path to relaunch.
pub fn install_staged_update(staged: &StagedUpdate) -> Result<PathBuf, String> {
    current_support().map_err(str::to_string)?;
    let exe = std::env::current_exe().map_err(|e| format!("Locate executable: {e}"))?;
    if cfg!(target_os = "macos") {
        let target = installed_app_bundle(&exe).map_err(str::to_string)?;
        let staged_in_apps = target
            .parent()
            .unwrap_or_else(|| Path::new("/Applications"))
            .join(format!(".vile-staged-{}.app", staged.version));
        let _ = std::fs::remove_dir_all(&staged_in_apps);
        copy_dir_recursive(&staged.payload_path, &staged_in_apps)?;
        let res = swap_app_bundle(&staged_in_apps, &target);
        let _ = std::fs::remove_dir_all(&staged.staging_dir);
        res?;
        Ok(target)
    } else {
        let _ = std::fs::remove_dir_all(&staged.staging_dir);
        Ok(exe)
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("Create {}: {e}", dst.display()))?;
    let entries = std::fs::read_dir(src).map_err(|e| format!("Read {}: {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Dir entry: {e}"))?;
        let sp = entry.path();
        let dp = dst.join(entry.file_name());
        let ft = entry
            .file_type()
            .map_err(|e| format!("Stat {}: {e}", sp.display()))?;
        if ft.is_dir() {
            copy_dir_recursive(&sp, &dp)?;
        } else if ft.is_file() {
            let mut data = Vec::new();
            std::fs::File::open(&sp)
                .and_then(|mut f| f.read_to_end(&mut data))
                .map_err(|e| format!("Read {}: {e}", sp.display()))?;
            std::fs::write(&dp, data).map_err(|e| format!("Write {}: {e}", dp.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = std::fs::metadata(&sp) {
                    let _ = std::fs::set_permissions(&dp, meta.permissions());
                    let _ = meta.permissions().mode();
                }
            }
        }
    }
    Ok(())
}

/// Launches the updated application after a successful swap.
pub fn relaunch_app(target: &Path) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        std::process::Command::new("open")
            .arg("-n")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Launch updated bundle: {e}"))?;
    } else {
        std::process::Command::new(target)
            .spawn()
            .map_err(|e| format!("Launch updated binary: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    fn synthetic_sig() -> String {
        let mut sig_bytes = Vec::with_capacity(74);
        sig_bytes.extend_from_slice(b"ED");
        sig_bytes.extend_from_slice(&[0u8; 8]);
        sig_bytes.extend_from_slice(&[0u8; 64]);
        let global_sig = [0u8; 64];
        format!(
            "untrusted comment: sig\n{}\ntrusted comment: timestamp:1\tfile:test.tar.gz\n{}",
            BASE64.encode(&sig_bytes),
            BASE64.encode(global_sig),
        )
    }

    #[test]
    fn pinned_public_key_decodes_with_expected_id() {
        let pk = decode_public_key().expect("pinned pubkey must decode");
        // Verify a bogus signature fails cleanly rather than panicking.
        let fake_sig = synthetic_sig();
        let parsed = parse_signature(&fake_sig).expect("synthetic signature parses");
        assert!(pk.verify(b"payload", &parsed, false).is_err());
    }

    #[test]
    fn version_check_rejects_downgrade_or_equal_before_install() {
        let sig = synthetic_sig();
        assert!(verify_archive_and_version(b"bytes", &sig, "0.8.0", "0.8.0").is_err());
        assert!(verify_archive_and_version(b"bytes", &sig, "v0.7.9", "0.8.0").is_err());
        // Newer version passes version check then fails signature check on fake sig.
        let err = verify_archive_and_version(b"bytes", &sig, "v0.9.0", "0.8.0").unwrap_err();
        assert!(
            err.contains("signature verification failed")
                || err.contains("Signature verification failed"),
            "err: {err}"
        );
    }

    #[test]
    fn extract_app_bundle_unpacks_and_rejects_traversal() {
        let tmp = std::env::temp_dir().join("vile-updater-test-extract");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // Build a valid tar.gz containing `vile.app/Contents/MacOS/vile-app`.
        let mut buf = Vec::new();
        {
            let gz = GzEncoder::new(&mut buf, Compression::default());
            let mut tar = tar::Builder::new(gz);
            let mut header = tar::Header::new_gnu();
            let payload = b"binary-bytes";
            header.set_size(payload.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(
                &mut header,
                "vile.app/Contents/MacOS/vile-app",
                &payload[..],
            )
            .unwrap();
            tar.finish().unwrap();
        }
        let app = extract_app_bundle(&buf, &tmp.join("ok")).expect("valid bundle extracts");
        assert_eq!(app.file_name().unwrap(), "vile.app");
        assert!(app.join("Contents/MacOS/vile-app").is_file());

        // Path traversal is rejected (write raw GNU tar bytes bypassing Builder safety).
        let mut bad_buf = Vec::new();
        {
            let mut gz = GzEncoder::new(&mut bad_buf, Compression::default());
            let mut header = tar::Header::new_gnu();
            let payload = b"evil";
            header.set_size(payload.len() as u64);
            header.set_mode(0o644);
            header.as_gnu_mut().unwrap().name[..11].copy_from_slice(b"../evil.txt");
            header.set_cksum();
            gz.write_all(header.as_bytes()).unwrap();
            gz.write_all(payload).unwrap();
            gz.write_all(&[0u8; 512 - 4]).unwrap();
            gz.write_all(&[0u8; 1024]).unwrap();
            gz.finish().unwrap();
        }
        assert!(extract_app_bundle(&bad_buf, &tmp.join("bad")).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn swap_app_bundle_replaces_target_atomically() {
        let tmp = std::env::temp_dir().join("vile-updater-test-swap");
        let _ = std::fs::remove_dir_all(&tmp);
        let staged = tmp.join(".staged.app");
        let target = tmp.join("vile.app");
        std::fs::create_dir_all(staged.join("Contents")).unwrap();
        std::fs::write(staged.join("Contents/version"), "0.9.0").unwrap();
        std::fs::create_dir_all(target.join("Contents")).unwrap();
        std::fs::write(target.join("Contents/version"), "0.8.0").unwrap();

        swap_app_bundle(&staged, &target).expect("swap succeeds");
        assert!(!staged.exists());
        assert_eq!(
            std::fs::read_to_string(target.join("Contents/version")).unwrap(),
            "0.9.0"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn debug_build_reports_unsupported_reason() {
        assert_eq!(current_support(), Err(UNSUPPORTED_REASON));
    }
}
