use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use base64::Engine;
use flate2::read::GzDecoder;
use serde_json::json;
use sha2::{Digest, Sha256};
use tar::Archive;
use uuid::Uuid;

use crate::core_client::{CoreClient, runtime};
use crate::i18n::{tr, tr_args};

const ALLOWED_RELEASE_PATH_PREFIX: &str = "/xlanyleeet/gradient-launcher/releases/download/";
const UPDATE_PUBLIC_KEY_B64: Option<&str> = option_env!("GRADIENT_UPDATE_PUBLIC_KEY");

pub enum UpdateOutcome {
    Restarting,
    OpenInBrowser(String),
}

fn update_public_key() -> Option<&'static str> {
    UPDATE_PUBLIC_KEY_B64.map(str::trim).filter(|s| !s.is_empty())
}

pub async fn install_update(core: &CoreClient, download_url: &str) -> Result<UpdateOutcome, String> {
    validate_download_url(download_url)?;
    // Збірка без публічного ключа не може перевірити підпис: не встановлюємо
    // оновлення автоматично, а відкриваємо сторінку релізу для ручного завантаження.
    if update_public_key().is_none() {
        return Ok(UpdateOutcome::OpenInBrowser(download_url.to_owned()));
    }
    core.call::<serde_json::Value>(json!({ "method": "prepare_launcher_update" }))
        .await?;
    let outcome = download_and_apply(core, download_url).await;
    if !matches!(outcome, Ok(UpdateOutcome::Restarting)) {
        // Оновлення не встановлено: повертаємо ядро в робочий стан.
        let _ = core
            .call::<serde_json::Value>(json!({ "method": "cancel_launcher_update" }))
            .await;
    }
    outcome
}

async fn download_and_apply(core: &CoreClient, download_url: &str) -> Result<UpdateOutcome, String> {

    let url = download_url.to_owned();
    let appimage_env = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let current_exe = std::env::current_exe().ok();
    let core_for_shutdown = core.clone();

    let result = runtime()
        .spawn(async move {
            let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 5 {
                    return attempt.error(tr("Забагато перенаправлень при завантаженні оновлення."));
                }
                let url = attempt.url();
                let host = url.host_str().unwrap_or_default();
                let allowed_host = matches!(
                    host,
                    "github.com"
                        | "objects.githubusercontent.com"
                        | "release-assets.githubusercontent.com"
                );
                if url.scheme() == "https" && allowed_host {
                    attempt.follow()
                } else {
                    attempt.error(tr("Перенаправлення на недовірене джерело оновлення заблоковано."))
                }
            });

            let client = reqwest::Client::builder()
                .user_agent("Gradient-Native-Linux")
                .https_only(true)
                .redirect(redirect_policy)
                .timeout(Duration::from_secs(120))
                .build()
                .map_err(|e| e.to_string())?;
            let resp = client
                .get(&url)
                .send()
                .await
                .map_err(|e| tr_args("Помилка завантаження оновлення: {0}", &[&e]))?;
            if !resp.status().is_success() {
                return Err(tr_args("Сервер повернув помилку {0}", &[&resp.status()]));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| tr_args("Помилка читання пакета оновлення: {0}", &[&e]))?;

            if let Some(appimage_path) = appimage_env.filter(|_| url.ends_with(".AppImage")) {
                verify_appimage_bytes(&bytes)?;
                fetch_and_verify_sha256(&client, &url, &bytes).await?;
                verify_ed25519_signature(&client, &url, &bytes).await?;
                if let Some(parent) = appimage_path.parent() {
                    if is_dir_writable(parent) {
                        let tmp = parent.join(format!(
                            ".gradient-update-{}.AppImage.tmp",
                            Uuid::new_v4()
                        ));
                        {
                            let mut file = OpenOptions::new()
                                .write(true)
                                .create_new(true)
                                .open(&tmp)
                                .map_err(|e| e.to_string())?;
                            file.write_all(&bytes).map_err(|e| e.to_string())?;
                            file.sync_all().map_err(|e| e.to_string())?;
                        }
                        ensure_regular_file(&tmp)?;
                        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
                            .map_err(|e| e.to_string())?;
                        std::fs::rename(&tmp, &appimage_path).map_err(|e| e.to_string())?;
                        ensure_regular_file(&appimage_path)?;
                        core_for_shutdown.shutdown_async().await;
                        let _ = Command::new(&appimage_path).spawn();
                        return Ok(UpdateOutcome::Restarting);
                    }
                }
            }

            if url.ends_with(".tar.gz") {
                if let Some(exe_path) = current_exe {
                    if let Some(dir) = exe_path.parent() {
                        if is_dir_writable(dir) {
                            fetch_and_verify_sha256(&client, &url, &bytes).await?;
                            verify_ed25519_signature(&client, &url, &bytes).await?;

                            let cursor = std::io::Cursor::new(bytes.as_ref());
                            let gz = GzDecoder::new(cursor);
                            let mut archive = Archive::new(gz);
                            let stage =
                                dir.join(format!(".gradient-update-stage-{}", Uuid::new_v4()));
                            std::fs::create_dir(&stage).map_err(|e| e.to_string())?;
                            if let Err(err) = archive.unpack(&stage) {
                                let _ = std::fs::remove_dir_all(&stage);
                                return Err(err.to_string());
                            }

                            let mut staged_bins = Vec::new();
                            for bin in ["gradient-linux", "gradient-core"] {
                                let src = stage.join(bin);
                                if std::fs::symlink_metadata(&src).is_ok() {
                                    if let Err(err) = ensure_regular_file(&src)
                                        .and_then(|_| verify_elf_file(&src))
                                    {
                                        let _ = std::fs::remove_dir_all(&stage);
                                        return Err(err);
                                    }
                                    staged_bins.push((src, dir.join(bin)));
                                }
                            }

                            if staged_bins.is_empty() {
                                let _ = std::fs::remove_dir_all(&stage);
                                return Err(
                                    tr("Архів оновлення не містить виконуваних файлів.")
                                );
                            }

                            for (src, dst) in staged_bins {
                                std::fs::set_permissions(
                                    &src,
                                    std::fs::Permissions::from_mode(0o755),
                                )
                                .map_err(|e| e.to_string())?;
                                std::fs::rename(&src, &dst).map_err(|e| e.to_string())?;
                            }
                            let _ = std::fs::remove_dir_all(&stage);
                            ensure_regular_file(&exe_path)?;
                            core_for_shutdown.shutdown_async().await;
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

async fn fetch_and_verify_sha256(
    client: &reqwest::Client,
    url: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let sha_url = format!("{url}.sha256");
    let sha_resp = client
        .get(&sha_url)
        .send()
        .await
        .map_err(|e| tr_args("Не вдалося завантажити контрольну суму SHA-256: {0}", &[&e]))?;
    if !sha_resp.status().is_success() {
        return Err(tr_args("Контрольна сума SHA-256 недоступна (HTTP {0}).", &[&sha_resp.status()]));
    }
    let sha_text = sha_resp
        .text()
        .await
        .map_err(|e| tr_args("Помилка читання контрольної суми SHA-256: {0}", &[&e]))?;
    let expected = parse_sha256_hex(&sha_text)?;
    verify_sha256(bytes, &expected)
}

fn ensure_regular_file(path: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() {
        return Err(tr_args("Файл оновлення {0} не є звичайним файлом.", &[&path.display()]));
    }
    Ok(())
}

fn verify_elf_file(path: &Path) -> Result<(), String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut header = [0u8; 4];
    file.read_exact(&mut header)
        .map_err(|_| tr("Файл оновлення має некоректний формат ELF."))?;
    verify_appimage_bytes(&header)
}

pub fn validate_download_url(download_url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(download_url)
        .map_err(|_| tr("Некоректне посилання для оновлення."))?;
    if parsed.scheme() != "https" {
        return Err(tr("Посилання на оновлення має використовувати HTTPS."));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.port().is_some() {
        return Err(tr("Некоректне посилання для оновлення."));
    }
    let host = parsed.host_str().unwrap_or_default();
    if host != "github.com" || !parsed.path().starts_with(ALLOWED_RELEASE_PATH_PREFIX) {
        return Err(tr_args("Недовірене джерело оновлення: {0}", &[&host]));
    }
    Ok(())
}

pub fn verify_appimage_bytes(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 4 || !bytes.starts_with(b"\x7fELF") {
        return Err(tr("Завантажений AppImage має некоректний формат ELF."));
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
        return Err(tr("Некоректний формат контрольної суми SHA-256."));
    }
    Ok(token)
}

pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), String> {
    let digest = Sha256::digest(bytes);
    let actual = digest.iter().map(|b| format!("{b:02x}")).collect::<String>();
    if actual != expected_hex {
        return Err(tr("Контрольна сума SHA-256 оновлення не збігається."));
    }
    Ok(())
}

async fn verify_ed25519_signature(
    client: &reqwest::Client,
    url: &str,
    data: &[u8],
) -> Result<(), String> {
    let Some(public_key_b64) = update_public_key() else {
        return Err(tr("Ця збірка не містить ключа перевірки підпису оновлень."));
    };
    let sig_url = format!("{url}.sig");
    let resp = client
        .get(&sig_url)
        .send()
        .await
        .map_err(|e| tr_args("Не вдалося завантажити підпис оновлення: {0}", &[&e]))?;
    if !resp.status().is_success() {
        return Err(tr_args("Файл підпису оновлення недоступний (HTTP {0}).", &[&resp.status()]));
    }
    let sig_b64 = resp.text().await.map_err(|e| e.to_string())?;
    verify_ed25519_bytes(data, &sig_b64, public_key_b64)
}

pub fn verify_ed25519_bytes(
    data: &[u8],
    signature_b64: &str,
    public_key_b64: &str,
) -> Result<(), String> {
    let pk = base64::engine::general_purpose::STANDARD
        .decode(public_key_b64.trim())
        .map_err(|_| tr("Некоректний публічний ключ оновлення."))?;
    let sig = base64::engine::general_purpose::STANDARD
        .decode(signature_b64.trim())
        .map_err(|_| tr("Некоректний підпис оновлення."))?;
    if pk.len() != 32 || sig.len() != 64 {
        return Err(tr("Некоректна довжина ключа або підпису оновлення."));
    }
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &pk)
        .verify(data, &sig)
        .map_err(|_| tr("Криптографічний підпис оновлення недійсний."))
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".gradient-write-probe-{}", Uuid::new_v4()));
    if OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok()
    {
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
        assert!(validate_download_url("http://github.com/xlanyleeet/gradient-launcher/releases/download/v1/a.AppImage").is_err());
        assert!(validate_download_url("https://github.com/other/repo/releases/download/v1/a.AppImage").is_err());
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
