use std::fs::File;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::read::GzDecoder;
use serde_json::json;
use sha2::{Digest, Sha256};
use tar::Archive;

use crate::core_client::{CoreClient, runtime};

pub enum UpdateOutcome {
    Restarting,
    OpenInBrowser(String),
}

pub async fn install_update(core: &CoreClient, download_url: &str) -> Result<UpdateOutcome, String> {
    validate_download_url(download_url)?;
    core.call::<serde_json::Value>(json!({ "method": "prepare_launcher_update" }))
        .await?;

    let url = download_url.to_owned();
    let appimage_env = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let current_exe = std::env::current_exe().ok();
    let core_for_shutdown = core.clone();

    let result = runtime()
        .spawn(async move {
            let client = reqwest::Client::builder()
                .user_agent("Gradient-Native-Linux")
                .https_only(true)
                .build()
                .map_err(|e| e.to_string())?;
            let resp = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("Помилка завантаження оновлення: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("Сервер повернув помилку {}", resp.status()));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| format!("Помилка читання пакета оновлення: {e}"))?;

            if let Some(appimage_path) = appimage_env.filter(|_| url.ends_with(".AppImage")) {
                verify_appimage_bytes(&bytes)?;
                if let Ok(sha_resp) = client.get(format!("{url}.sha256")).send().await {
                    if sha_resp.status().is_success() {
                        if let Ok(sha_text) = sha_resp.text().await {
                            let expected = parse_sha256_hex(&sha_text)?;
                            verify_sha256(&bytes, &expected)?;
                        }
                    }
                }
                if let Some(parent) = appimage_path.parent() {
                    if is_dir_writable(parent) {
                        let tmp = parent.join(".gradient-update.AppImage.tmp");
                        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
                        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
                            .map_err(|e| e.to_string())?;
                        std::fs::rename(&tmp, &appimage_path).map_err(|e| e.to_string())?;
                        core_for_shutdown.shutdown();
                        let _ = Command::new(&appimage_path).spawn();
                        return Ok(UpdateOutcome::Restarting);
                    }
                }
            }

            if url.ends_with(".tar.gz") {
                if let Some(exe_path) = current_exe {
                    if let Some(dir) = exe_path.parent() {
                        if is_dir_writable(dir) {
                            let cursor = std::io::Cursor::new(bytes.as_ref());
                            let gz = GzDecoder::new(cursor);
                            let mut archive = Archive::new(gz);
                            let stage = dir.join(".gradient-update-stage");
                            let _ = std::fs::remove_dir_all(&stage);
                            std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
                            archive.unpack(&stage).map_err(|e| e.to_string())?;

                            for bin in ["gradient-linux", "gradient-core"] {
                                let src = stage.join(bin);
                                if src.is_file() {
                                    let dst = dir.join(bin);
                                    let _ = std::fs::set_permissions(
                                        &src,
                                        std::fs::Permissions::from_mode(0o755),
                                    );
                                    std::fs::rename(&src, &dst).map_err(|e| e.to_string())?;
                                }
                            }
                            let _ = std::fs::remove_dir_all(&stage);
                            core_for_shutdown.shutdown();
                            let _ = Command::new(&exe_path).spawn();
                            return Ok(UpdateOutcome::Restarting);
                        }
                    }
                }
            }

            Ok(UpdateOutcome::OpenInBrowser(url))
        })
        .await
        .map_err(|e| e.to_string())??;

    Ok(result)
}

pub fn validate_download_url(download_url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(download_url)
        .map_err(|_| "Некоректне посилання для оновлення.".to_owned())?;
    if parsed.scheme() != "https" {
        return Err("Посилання на оновлення має використовувати HTTPS.".to_owned());
    }
    let host = parsed.host_str().unwrap_or_default();
    if host != "github.com" && !host.ends_with(".githubusercontent.com") {
        return Err(format!("Недовірене джерело оновлення: {host}"));
    }
    Ok(())
}

pub fn verify_appimage_bytes(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 4 || !bytes.starts_with(b"\x7fELF") {
        return Err("Завантажений AppImage має некоректний формат ELF.".to_owned());
    }
    Ok(())
}

pub fn parse_sha256_hex(raw: &str) -> Result<String, String> {
    let token = raw
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Некоректний формат контрольної суми SHA-256.".to_owned());
    }
    Ok(token)
}

pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), String> {
    let digest = Sha256::digest(bytes);
    let actual = digest.iter().map(|b| format!("{b:02x}")).collect::<String>();
    if actual != expected_hex {
        return Err("Контрольна сума SHA-256 оновлення не збігається.".to_owned());
    }
    Ok(())
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(".gradient-write-probe");
    if File::create(&probe).is_ok() {
        let _ = std::fs::remove_file(probe);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_github_https_urls() {
        assert!(validate_download_url("https://github.com/xlanyleeet/gradient-launcher/releases/download/native-v0.6.4/gradient-native-linux-x86_64.AppImage").is_ok());
        assert!(validate_download_url("http://github.com/a/b").is_err());
        assert!(validate_download_url("https://evil.example.com/a.AppImage").is_err());
    }

    #[test]
    fn parses_and_verifies_sha256_and_elf() {
        let hex = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(
            parse_sha256_hex(&format!("{hex}  gradient-native-linux-x86_64.AppImage\n")).unwrap(),
            hex
        );
        assert!(parse_sha256_hex("invalid").is_err());
        assert!(verify_sha256(b"", hex).is_ok());
        assert!(verify_sha256(b"abc", hex).is_err());

        assert!(verify_appimage_bytes(b"\x7fELF\x02\x01").is_ok());
        assert!(verify_appimage_bytes(b"HTML").is_err());
    }
}
