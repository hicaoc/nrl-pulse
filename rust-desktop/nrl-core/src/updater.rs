use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const LATEST_MANIFEST_URL: &str =
    "https://github.com/hicaoc/nrl-pulse/releases/latest/download/latest.json";
pub const RELEASES_PAGE_URL: &str = "https://github.com/hicaoc/nrl-pulse/releases/latest";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlatformUpdate {
    pub url: String,
    #[serde(default)]
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub platforms: HashMap<String, PlatformUpdate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub notes: String,
    pub pub_date: String,
    pub download_url: String,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateApplyResult {
    RestartingNow,
    OpenedInstaller(PathBuf),
}

pub fn is_auto_update_enabled() -> bool {
    if cfg!(any(feature = "mas", feature = "store")) {
        return false;
    }
    #[cfg(target_os = "windows")]
    if let Ok(exe) = std::env::current_exe() {
        let lower = exe.to_string_lossy().to_ascii_lowercase();
        if lower.contains("\\windowsapps\\") {
            return false;
        }
    }
    true
}

pub fn current_platform_key() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        return "windows-x86_64";
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        return "linux-x86_64";
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return "darwin-aarch64";
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        return "darwin-x86_64";
    }
    #[allow(unreachable_code)]
    ""
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn select_update_from_manifest(
    manifest: &UpdateManifest,
    current_version: &str,
    platform_key: &str,
) -> Option<UpdateInfo> {
    if !is_newer_version(&manifest.version, current_version) {
        return None;
    }
    let plat = manifest.platforms.get(platform_key)?;
    let url = plat.url.trim();
    if url.is_empty() {
        return None;
    }
    Some(UpdateInfo {
        current_version: current_version.trim().trim_start_matches(['v', 'V']).to_string(),
        latest_version: manifest.version.trim().trim_start_matches(['v', 'V']).to_string(),
        notes: manifest.notes.clone(),
        pub_date: manifest.pub_date.clone(),
        download_url: url.to_string(),
        sha256: plat.sha256.trim().to_ascii_lowercase(),
    })
}

pub fn verify_sha256_hex(actual_hex: &str, expected_hex: &str) -> Result<(), String> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if expected.is_empty() {
        return Ok(());
    }
    let actual = actual_hex.trim().to_ascii_lowercase();
    if actual != expected {
        return Err(format!(
            "SHA-256 checksum mismatch (expected {expected}, got {actual})"
        ));
    }
    Ok(())
}

pub async fn check_for_update(current_version: &str) -> Result<Option<UpdateInfo>, String> {
    if !is_auto_update_enabled() {
        return Ok(None);
    }
    let platform_key = current_platform_key();
    if platform_key.is_empty() {
        return Ok(None);
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("NRL-Pulse-Updater")
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {e}"))?;

    let resp = client
        .get(LATEST_MANIFEST_URL)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch update manifest: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Update server returned HTTP {}", resp.status()));
    }
    let manifest: UpdateManifest = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse update manifest: {e}"))?;

    Ok(select_update_from_manifest(
        &manifest,
        current_version,
        platform_key,
    ))
}

fn update_temp_filename(version: &str) -> String {
    let clean = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .replace(|c: char| !c.is_ascii_alphanumeric() && c != '.', "_");
    #[cfg(target_os = "windows")]
    {
        format!("nrl-pulse-update-v{clean}.exe")
    }
    #[cfg(target_os = "macos")]
    {
        format!("nrl-pulse-update-v{clean}.dmg")
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        format!("nrl-pulse-update-v{clean}.bin")
    }
}

pub async fn download_and_verify<F>(info: &UpdateInfo, on_progress: F) -> Result<PathBuf, String>
where
    F: Fn(u64, Option<u64>) + Send + 'static,
{
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .user_agent("NRL-Pulse-Updater")
        .build()
        .map_err(|e| format!("Failed to create download client: {e}"))?;

    let mut resp = client
        .get(&info.download_url)
        .send()
        .await
        .map_err(|e| format!("Failed to download update: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let total = resp.content_length();
    let dest = std::env::temp_dir().join(update_temp_filename(&info.latest_version));
    let mut file = std::fs::File::create(&dest)
        .map_err(|e| format!("Failed to create temp update file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    on_progress(0, total);

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| {
            let _ = std::fs::remove_file(&dest);
            format!("Download interrupted: {e}")
        })?
    {
        file.write_all(&chunk).map_err(|e| {
            let _ = std::fs::remove_file(&dest);
            format!("Failed to write update file: {e}")
        })?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;
        on_progress(downloaded, total);
    }
    file.flush().map_err(|e| {
        let _ = std::fs::remove_file(&dest);
        format!("Failed to flush update file: {e}")
    })?;
    drop(file);

    let digest_hex = hex::encode(hasher.finalize());
    if let Err(err) = verify_sha256_hex(&digest_hex, &info.sha256) {
        let _ = std::fs::remove_file(&dest);
        return Err(err);
    }
    Ok(dest)
}

fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".nrl-write-probe-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn apply_downloaded_update(downloaded: &Path) -> Result<UpdateApplyResult, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let current_exe =
            std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {e}"))?;
        let parent = current_exe.parent().unwrap_or_else(|| Path::new("."));
        if dir_is_writable(parent) {
            let pid = std::process::id();
            let dl_esc = downloaded.to_string_lossy().replace('\'', "''");
            let exe_esc = current_exe.to_string_lossy().replace('\'', "''");
            let script_path = std::env::temp_dir().join("nrl-pulse-apply-update.ps1");
            let script = format!(
                "$ErrorActionPreference = 'Stop'\n\
                 $pidToWait = {pid}\n\
                 $src = '{dl_esc}'\n\
                 $dst = '{exe_esc}'\n\
                 for ($i = 0; $i -lt 60; $i++) {{\n\
                   if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) {{ break }}\n\
                   Start-Sleep -Milliseconds 250\n\
                 }}\n\
                 Start-Sleep -Milliseconds 200\n\
                 for ($i = 0; $i -lt 10; $i++) {{\n\
                   try {{ Copy-Item -LiteralPath $src -Destination $dst -Force; break }}\n\
                   catch {{ Start-Sleep -Milliseconds 300 }}\n\
                 }}\n\
                 Start-Process -FilePath $dst\n\
                 Remove-Item -LiteralPath $src -Force -ErrorAction SilentlyContinue\n\
                 Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue\n"
            );
            std::fs::write(&script_path, script)
                .map_err(|e| format!("Failed to write update helper script: {e}"))?;
            std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-WindowStyle",
                    "Hidden",
                    "-File",
                    &script_path.to_string_lossy(),
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("Failed to launch update helper: {e}"))?;
            Ok(UpdateApplyResult::RestartingNow)
        } else {
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{}", downloaded.to_string_lossy()))
                .spawn();
            Ok(UpdateApplyResult::OpenedInstaller(downloaded.to_path_buf()))
        }
    }

    #[cfg(target_os = "macos")]
    {
        let final_path = if let Some(downloads) = dirs::download_dir() {
            let name = downloaded
                .file_name()
                .unwrap_or_else(|| std::ffi::OsStr::new("NRL-Pulse-Update.dmg"));
            let target = downloads.join(name);
            if std::fs::copy(downloaded, &target).is_ok() {
                let _ = std::fs::remove_file(downloaded);
                target
            } else {
                downloaded.to_path_buf()
            }
        } else {
            downloaded.to_path_buf()
        };
        std::process::Command::new("open")
            .arg(&final_path)
            .spawn()
            .map_err(|e| format!("Failed to open DMG installer: {e}"))?;
        Ok(UpdateApplyResult::OpenedInstaller(final_path))
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(downloaded)
            .map_err(|e| format!("Failed to read downloaded binary metadata: {e}"))?
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(downloaded, perms)
            .map_err(|e| format!("Failed to set executable permissions: {e}"))?;

        let current_exe =
            std::env::current_exe().map_err(|e| format!("Cannot locate current binary: {e}"))?;
        let parent = current_exe.parent().unwrap_or_else(|| Path::new("."));
        if dir_is_writable(parent) {
            let staged = parent.join(".nrl-pulse.update.tmp");
            std::fs::copy(downloaded, &staged)
                .map_err(|e| format!("Failed to stage updated binary: {e}"))?;
            let mut sp = std::fs::metadata(&staged)
                .map_err(|e| format!("Failed to read staged binary metadata: {e}"))?
                .permissions();
            sp.set_mode(0o755);
            std::fs::set_permissions(&staged, sp)
                .map_err(|e| format!("Failed to chmod staged binary: {e}"))?;
            std::fs::rename(&staged, &current_exe)
                .map_err(|e| format!("Failed to replace binary: {e}"))?;
            let _ = std::fs::remove_file(downloaded);
            std::process::Command::new(&current_exe)
                .spawn()
                .map_err(|e| format!("Failed to restart updated app: {e}"))?;
            Ok(UpdateApplyResult::RestartingNow)
        } else {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
            Ok(UpdateApplyResult::OpenedInstaller(downloaded.to_path_buf()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert_eq!(parse_semver("v0.3.1"), Some((0, 3, 1)));
        assert_eq!(parse_semver("1.2.3-beta.1"), Some((1, 2, 3)));
        assert!(is_newer_version("v0.3.1", "0.3.0"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
        assert!(!is_newer_version("v0.3.0", "0.3.0"));
        assert!(!is_newer_version("0.2.17", "0.3.0"));
    }

    #[test]
    fn manifest_parsing_and_platform_lookup() {
        let json = r#"{
            "version": "v0.4.0",
            "notes": "Test release",
            "pub_date": "2027-01-03T00:00:00Z",
            "platforms": {
                "windows-x86_64": { "url": "https://example.com/app.exe", "sha256": "ABCD" }
            }
        }"#;
        let m: UpdateManifest = serde_json::from_str(json).unwrap();
        let info = select_update_from_manifest(&m, "0.3.0", "windows-x86_64").unwrap();
        assert_eq!(info.latest_version, "0.4.0");
        assert_eq!(info.current_version, "0.3.0");
        assert_eq!(info.sha256, "abcd");
        assert!(select_update_from_manifest(&m, "0.4.0", "windows-x86_64").is_none());
        assert!(select_update_from_manifest(&m, "0.3.0", "linux-x86_64").is_none());
    }

    #[test]
    fn sha256_verification_detects_mismatch() {
        assert!(verify_sha256_hex("deadbeef", "").is_ok());
        assert!(verify_sha256_hex("DeadBeef", "deadbeef").is_ok());
        assert!(verify_sha256_hex("deadbeef", "cafebabe").is_err());
    }
}
