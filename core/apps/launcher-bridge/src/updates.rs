use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::LazyLock;
use std::time::Duration;

const REPOSITORY: &str = "xlanyleeet/gradient-launcher";
const RELEASE_PREFIX: &str = "native-v";
const PAGE_SIZE: usize = 20;
const MAX_PAGES: usize = 5;
const EMBEDDED_CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

static GITHUB_CLIENT: LazyLock<std::result::Result<reqwest::Client, String>> =
    LazyLock::new(|| {
        let installed = option_env!("GRADIENT_NATIVE_VERSION")
            .unwrap_or(env!("CARGO_PKG_VERSION"));
        reqwest::Client::builder()
            .user_agent(format!("Gradient-Native/{installed}"))
            .https_only(true)
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|err| format!("Failed to build HTTP client: {err}"))
    });

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
}

fn version(value: &str) -> Option<[u32; 3]> {
    let mut parts = value.split('.');
    let mut result = [0; 3];
    for number in &mut result {
        let part = parts.next()?;
        if part.is_empty()
            || part.len() > 4
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

fn packages() -> super::Result<&'static [&'static str]> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok(&["gradient-native-windows-x64.zip"]),
        ("macos", "aarch64") => Ok(&[
            "gradient-native-macos-arm64.dmg",
            "gradient-native-macos-arm64.tar.gz",
        ]),
        ("macos", "x86_64") => Ok(&[
            "gradient-native-macos-x86_64.dmg",
            "gradient-native-macos-x86_64.tar.gz",
        ]),
        ("linux", "x86_64") => Ok(&[
            "gradient-native-linux-x86_64.AppImage",
            "gradient-native-linux-x86_64.tar.gz",
        ]),
        ("linux", "aarch64") => Ok(&[
            "gradient-native-linux-arm64.AppImage",
            "gradient-native-linux-arm64.tar.gz",
        ]),
        _ => Err("Для цієї платформи немає релізного пакета Gradient.".into()),
    }
}

pub(super) async fn check() -> super::Result<Value> {
    let installed = option_env!("GRADIENT_NATIVE_VERSION")
        .unwrap_or(env!("CARGO_PKG_VERSION"));
    let installed_version =
        version(installed).ok_or("Невідома версія Gradient.")?;
    let packages = packages()?;
    let client = GITHUB_CLIENT.as_ref().map_err(|err| err.clone())?;
    let endpoint =
        format!("https://api.github.com/repos/{REPOSITORY}/releases");
    let mut latest = None;
    let mut page = 1;
    loop {
        let response = client
            .get(&endpoint)
            .query(&[("per_page", PAGE_SIZE), ("page", page)])
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .await
            .map_err(|err| -> Box<dyn std::error::Error + Send + Sync> {
                if err.is_connect() || err.is_timeout() {
                    "Немає підключення до інтернету. Перевірка оновлень недоступна в офлайн-режимі.".into()
                } else {
                    err.into()
                }
            })?;
        if matches!(response.status().as_u16(), 403 | 429) {
            return Err(
                "Перевищено ліміт запитів GitHub API. Спробуйте пізніше.".into(),
            );
        }
        let releases: Vec<Release> = response.error_for_status()?.json().await?;
        let last = releases.len() < PAGE_SIZE;
        for entry in releases {
            if entry.draft || entry.prerelease {
                continue;
            }
            let Some(number) = entry
                .tag_name
                .strip_prefix(RELEASE_PREFIX)
                .and_then(version)
            else {
                continue;
            };
            if number > installed_version
                && latest.as_ref().is_none_or(|(old, _, _, _, _)| number > *old)
            {
                if let Some(&package) = packages.iter().find(|&&package| {
                    entry.assets.iter().any(|asset| {
                        asset.name == package
                            && asset.state == "uploaded"
                            && asset.size > 0
                    })
                }) {
                    let sha256_name = format!("{package}.sha256");
                    let sig_name = format!("{package}.sig");
                    let has_asset = |name: &str| {
                        entry.assets.iter().any(|asset| {
                            asset.name == name
                                && asset.state == "uploaded"
                                && asset.size > 0
                        })
                    };
                    let sha256_url = has_asset(&sha256_name).then(|| {
                        format!(
                            "https://github.com/{REPOSITORY}/releases/download/{}/{sha256_name}",
                            entry.tag_name
                        )
                    });
                    let signature_url = has_asset(&sig_name).then(|| {
                        format!(
                            "https://github.com/{REPOSITORY}/releases/download/{}/{sig_name}",
                            entry.tag_name
                        )
                    });
                    latest = Some((
                        number,
                        entry.tag_name,
                        package,
                        sha256_url,
                        signature_url,
                    ));
                }
            }
        }
        if latest.is_some() || last || page >= MAX_PAGES {
            break;
        }
        page += 1;
    }

    let available = latest.map(|(_, tag, package, sha256_url, signature_url)| json!({
        "version": tag.strip_prefix(RELEASE_PREFIX).unwrap_or(&tag),
        "download_url": format!("https://github.com/{REPOSITORY}/releases/download/{tag}/{package}"),
        "sha256_url": sha256_url,
        "signature_url": signature_url,
    }));
    Ok(json!({ "installed": installed, "available": available }))
}

pub(super) async fn whats_new() -> super::Result<Value> {
    if let Ok(client) = GITHUB_CLIENT.as_ref() {
        let endpoint = format!("https://api.github.com/repos/{REPOSITORY}/releases");
        if let Ok(response) = client
            .get(&endpoint)
            .timeout(Duration::from_secs(8))
            .query(&[("per_page", 10usize), ("page", 1usize)])
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .await
        {
            if response.status().is_success() {
                if let Ok(releases) = response.json::<Vec<Release>>().await {
                    if let Some(entry) = releases.into_iter().find(|r| {
                        !r.draft
                            && !r.prerelease
                            && r.tag_name
                                .strip_prefix(RELEASE_PREFIX)
                                .and_then(version)
                                .is_some()
                            && r.body.as_deref().is_some_and(has_meaningful_release_notes)
                    }) {
                        let ver = entry
                            .tag_name
                            .strip_prefix(RELEASE_PREFIX)
                            .unwrap_or(&entry.tag_name)
                            .to_owned();
                        let date = entry
                            .published_at
                            .as_deref()
                            .and_then(|s| s.get(..10))
                            .map(str::to_owned);
                        let body = entry.body.unwrap_or_default().trim().to_owned();
                        let fallback_url = format!(
                            "https://github.com/{REPOSITORY}/releases/tag/{}",
                            entry.tag_name
                        );
                        let url = entry
                            .html_url
                            .filter(|u| u.starts_with("https://github.com/"))
                            .unwrap_or(fallback_url);
                        return Ok(json!({
                            "version": ver,
                            "date": date,
                            "body": body,
                            "url": url,
                            "source": "github",
                        }));
                    }
                }
            }
        }
    }

    let (ver, date, body) = parse_latest_changelog(EMBEDDED_CHANGELOG);
    Ok(json!({
        "version": ver,
        "date": date,
        "body": body,
        "url": format!("https://github.com/{REPOSITORY}/releases"),
        "source": "changelog",
    }))
}

fn has_meaningful_release_notes(body: &str) -> bool {
    body.lines().any(|line| {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return false;
        }
        let lower = trimmed.to_ascii_lowercase();
        !lower.starts_with("**full changelog**:") && !lower.starts_with("full changelog:")
    })
}

fn parse_latest_changelog(changelog: &str) -> (String, Option<String>, String) {
    let mut version_out = String::new();
    let mut date_out = None;
    let mut body_lines = Vec::new();
    let mut in_section = false;

    for line in changelog.lines() {
        if let Some(rest) = line.strip_prefix("## [") {
            if in_section {
                break;
            }
            if let Some((ver, after)) = rest.split_once(']') {
                version_out = ver.trim().to_owned();
                let date_part = after.trim().trim_start_matches('-').trim();
                if !date_part.is_empty() {
                    date_out = Some(date_part.to_owned());
                }
                in_section = true;
            }
        } else if in_section {
            body_lines.push(line);
        }
    }

    if version_out.is_empty() {
        version_out = option_env!("GRADIENT_NATIVE_VERSION")
            .unwrap_or(env!("CARGO_PKG_VERSION"))
            .to_owned();
    }
    let body = body_lines.join("\n").trim().to_owned();
    (version_out, date_out, body)
}

#[cfg(test)]
#[allow(dead_code)]
fn verify_ed25519_signature(
    payload: &[u8],
    signature_b64: &str,
    public_key_b64: &str,
) -> super::Result<()> {
    use base64::Engine;
    let pk = base64::engine::general_purpose::STANDARD
        .decode(public_key_b64.trim())
        .map_err(|_| "Некоректний публічний ключ Ed25519.")?;
    let sig = base64::engine::general_purpose::STANDARD
        .decode(signature_b64.trim())
        .map_err(|_| "Некоректний підпис Ed25519.")?;
    if pk.len() != 32 || sig.len() != 64 {
        return Err("Некоректна довжина ключа або підпису Ed25519.".into());
    }
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &pk)
        .verify(payload, &sig)
        .map_err(|_| "Криптографічний підпис оновлення недійсний.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    #[test]
    fn parses_latest_changelog_section() {
        let sample = "# Changelog\n\n## [1.2.3] - 2026-01-02\n\n- First change\n\n## [1.2.2] - 2026-01-01\n\n- Older change\n";
        let (sample_ver, sample_date, sample_body) = parse_latest_changelog(sample);
        assert_eq!(sample_ver, "1.2.3");
        assert_eq!(sample_date.as_deref(), Some("2026-01-02"));
        assert_eq!(sample_body, "- First change");

        let (ver, date, body) = parse_latest_changelog(EMBEDDED_CHANGELOG);
        assert!(version(&ver).is_some(), "expected valid semver, got {ver:?}");
        assert!(date.as_deref().is_some_and(|d| !d.is_empty()));
        assert!(!body.is_empty());
    }

    #[test]
    fn verifies_ed25519_update_signatures() {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let key_pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let payload = b"gradient-native-release-payload";
        let sig = key_pair.sign(payload);
        let pk_b64 = base64::engine::general_purpose::STANDARD.encode(key_pair.public_key().as_ref());
        let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig.as_ref());

        assert!(verify_ed25519_signature(payload, &sig_b64, &pk_b64).is_ok());
        assert!(verify_ed25519_signature(b"tampered", &sig_b64, &pk_b64).is_err());

        let other_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let other_pair = Ed25519KeyPair::from_pkcs8(other_pkcs8.as_ref()).unwrap();
        let other_pk_b64 =
            base64::engine::general_purpose::STANDARD.encode(other_pair.public_key().as_ref());
        assert!(verify_ed25519_signature(payload, &sig_b64, &other_pk_b64).is_err());
        assert!(verify_ed25519_signature(payload, "not-base64!!!", &pk_b64).is_err());
    }
}
