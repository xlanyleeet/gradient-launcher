use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageFormat, RgbaImage, imageops};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};
use theseus::{
    data::Credentials,
    minecraft_skins::{self, MinecraftSkinVariant, UrlOrBlob},
};
use tokio::sync::Mutex;
use url::Url;

struct OnlineTexture {
    url: Url,
    png: Vec<u8>,
    avatar: String,
}

static ONLINE_TEXTURE: Mutex<Option<OnlineTexture>> = Mutex::const_new(None);

pub(super) fn read_texture(path: &Path) -> super::Result<Vec<u8>> {
    const LIMIT: u64 = 1024 * 1024;
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("Виберіть PNG-файл скіна.".into());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("Виберіть PNG-файл скіна розміром до 1 МіБ.".into());
    }
    Ok(bytes)
}

pub(super) async fn current_preview() -> super::Result<Value> {
    if let Some(id) = active_offline_account().await? {
        let player_name = theseus::minecraft_auth::users()
            .await?
            .into_iter()
            .find(|account| account.offline_profile.id == id)
            .map(|account| account.offline_profile.name);
        let mut value = match offline_skin_async(id).await? {
            Some((png, slim)) => {
                tokio::task::spawn_blocking(move || preview(&png, slim))
                    .await
                    .map_err(|err| format!("Skin task failed: {err}"))??
            }
            None => Box::pin(default_preview()).await?,
        };
        if let Some(obj) = value.as_object_mut() {
            obj.insert("player_name".to_string(), json!(player_name));
            obj.insert("cape_texture".to_string(), Value::Null);
        }
        return Ok(value);
    }
    let Some(account) = theseus::minecraft_auth::users()
        .await?
        .into_iter()
        .find(|account| account.active)
    else {
        return Box::pin(default_preview()).await;
    };
    let player_name = account
        .online_profile()
        .await
        .map(|p| p.name.clone())
        .or_else(|| Some(account.offline_profile.name.clone()));
    let Some(profile) = account.online_profile_fresh().await else {
        let mut value = Box::pin(default_preview()).await?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("player_name".to_string(), json!(player_name));
            obj.insert("cape_texture".to_string(), Value::Null);
        }
        return Ok(value);
    };
    let Ok(skin) = profile.current_skin() else {
        let mut value = Box::pin(default_preview()).await?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("player_name".to_string(), json!(player_name));
            obj.insert("cape_texture".to_string(), Value::Null);
        }
        return Ok(value);
    };
    let mut value = {
        let mut cached = ONLINE_TEXTURE.lock().await;
        let texture = load_online_texture(&mut cached, &skin.url).await?;
        preview(
            &texture.png,
            matches!(skin.variant, MinecraftSkinVariant::Slim),
        )?
    };
    let cape_texture = fetch_equipped_cape_texture().await;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("player_name".to_string(), json!(player_name));
        obj.insert("cape_texture".to_string(), json!(cape_texture));
    }
    Ok(value)
}

async fn fetch_equipped_cape_texture() -> Option<String> {
    let capes = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        Box::pin(minecraft_skins::get_available_capes()),
    )
    .await
    .ok()?
    .ok()?;
    let equipped = capes.into_iter().find(|cape| cape.is_equipped)?;
    let bytes = fetch_texture_bytes(&equipped.texture).await?;
    Some(STANDARD.encode(bytes))
}

async fn fetch_texture_bytes(source: &Url) -> Option<Vec<u8>> {
    const MAX_TEXTURE_BYTES: usize = 2 * 1024 * 1024;
    static TEXTURE_CLIENT: std::sync::LazyLock<
        std::result::Result<reqwest::Client, String>,
    > = std::sync::LazyLock::new(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(4))
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|err| format!("Failed to build HTTP client: {err}"))
    });

    let mut url = source.clone();
    if url.scheme() == "http" && url.host_str() == Some("textures.minecraft.net") {
        let _ = url.set_scheme("https");
    }
    if url.scheme() == "data" {
        return tokio::time::timeout(
            std::time::Duration::from_secs(3),
            Box::pin(minecraft_skins::normalize_skin_texture(&UrlOrBlob::Url(url))),
        )
        .await
        .ok()?
        .ok()
        .map(|b| b.to_vec());
    }
    if url.scheme() != "https"
        || !matches!(
            url.host_str(),
            Some(
                "textures.minecraft.net"
                    | "cdn.modrinth.com"
                    | "sessionserver.mojang.com"
                    | "api.minecraftservices.com"
            )
        )
    {
        return None;
    }
    let client = TEXTURE_CLIENT.as_ref().ok()?;
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_TEXTURE_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len().saturating_add(chunk.len()) > MAX_TEXTURE_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    Some(bytes)
}

async fn default_preview() -> super::Result<Value> {
    let skin = minecraft_skins::get_fallback_default_skin()?;
    let texture = UrlOrBlob::Url(skin.texture.as_ref().clone());
    let png =
        Box::pin(minecraft_skins::normalize_skin_texture(&texture)).await?;
    preview(&png, matches!(skin.variant, MinecraftSkinVariant::Slim))
}

pub(super) async fn online_avatar(
    account: &Credentials,
) -> super::Result<Option<String>> {
    if !super::is_online().await {
        return Ok(None);
    }
    let Ok(result) = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        async {
            let Some(profile) = account.online_profile().await else {
                return Ok(None);
            };
            let Ok(skin) = profile.current_skin() else {
                return Ok(None);
            };
            let mut cached = ONLINE_TEXTURE.lock().await;
            Ok(Some(
                load_online_texture(&mut cached, &skin.url)
                    .await?
                    .avatar
                    .clone(),
            ))
        },
    )
    .await
    else {
        return Ok(None);
    };
    result
}

async fn load_online_texture<'a>(
    cached: &'a mut Option<OnlineTexture>,
    source: &Url,
) -> super::Result<&'a OnlineTexture> {
    let mut url = source.clone();
    if url.scheme() == "http"
        && url.host_str() == Some("textures.minecraft.net")
    {
        url.set_scheme("https")
            .map_err(|_| "Invalid Minecraft texture URL")?;
    }
    if cached.as_ref().is_none_or(|texture| texture.url != url) {
        let png = Box::pin(minecraft_skins::normalize_skin_texture(
            &UrlOrBlob::Url(url.clone()),
        ))
        .await?;
        let avatar = avatar_png(&png)?;
        return Ok(cached.insert(OnlineTexture {
            url,
            png: png.to_vec(),
            avatar,
        }));
    }
    Ok(cached.as_ref().expect("matched cached texture"))
}

fn decode_texture(bytes: &[u8]) -> super::Result<RgbaImage> {
    if bytes.len() < 24
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || &bytes[12..16] != b"IHDR"
        || bytes[16..20] != 64u32.to_be_bytes()
        || !(bytes[20..24] == 32u32.to_be_bytes()
            || bytes[20..24] == 64u32.to_be_bytes())
    {
        return Err("Скін має бути PNG 64×64 або 64×32.".into());
    }
    Ok(
        image::load_from_memory_with_format(bytes, ImageFormat::Png)?
            .into_rgba8(),
    )
}

fn render_preview_png(bytes: &[u8], slim: bool) -> super::Result<String> {
    let atlas = decode_texture(bytes)?;
    render_preview_from_atlas(&atlas, slim)
}

fn render_preview_from_atlas(
    atlas: &RgbaImage,
    slim: bool,
) -> super::Result<String> {
    let modern = atlas.height() == 64;
    let arm = if slim && modern { 3 } else { 4 };
    let mut front = RgbaImage::new(16, 32);
    let mut draw = |source: (u32, u32),
                    size: (u32, u32),
                    target: (i64, i64),
                    flip: bool| {
        let mut part =
            imageops::crop_imm(atlas, source.0, source.1, size.0, size.1)
                .to_image();
        if flip {
            imageops::flip_horizontal_in_place(&mut part);
        }
        imageops::overlay(&mut front, &part, target.0, target.1);
    };
    let parts = [
        ((8, 8), (40, 8), (8, 8), (4, 0)),
        ((20, 20), (20, 36), (8, 12), (4, 8)),
        ((44, 20), (44, 36), (arm, 12), (4 - i64::from(arm), 8)),
        ((36, 52), (52, 52), (arm, 12), (12, 8)),
        ((4, 20), (4, 36), (4, 12), (4, 20)),
        ((20, 52), (4, 52), (4, 12), (8, 20)),
    ];
    for (index, (base, overlay, size, target)) in parts.into_iter().enumerate()
    {
        if modern {
            draw(base, size, target, false);
            draw(overlay, size, target, false);
        } else {
            let mirror = index == 3 || index == 5;
            let source = if mirror { parts[index - 1].0 } else { base };
            draw(source, size, target, mirror);
        }
    }
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(imageops::resize(
        &front,
        128,
        256,
        imageops::FilterType::Nearest,
    ))
    .write_to(&mut png, ImageFormat::Png)?;
    Ok(STANDARD.encode(png.into_inner()))
}

fn render_cape_preview_png(bytes: &[u8]) -> super::Result<String> {
    let atlas = image::load_from_memory_with_format(bytes, ImageFormat::Png)?.into_rgba8();
    if atlas.width() < 11 || atlas.height() < 17 {
        return Err("Invalid cape texture size".into());
    }
    let front = imageops::crop_imm(&atlas, 1, 1, 10, 16).to_image();
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(imageops::resize(
        &front,
        80,
        128,
        imageops::FilterType::Nearest,
    ))
    .write_to(&mut png, ImageFormat::Png)?;
    Ok(STANDARD.encode(png.into_inner()))
}

pub(super) fn preview(bytes: &[u8], slim: bool) -> super::Result<Value> {
    let preview_b64 = render_preview_png(bytes, slim)?;
    Ok(json!({
        "preview": preview_b64,
        "texture": STANDARD.encode(bytes),
        "variant": if slim { "slim" } else { "classic" }
    }))
}

pub(super) fn is_offline(access_token: &str, refresh_token: &str) -> bool {
    access_token.is_empty() || access_token == "0" || refresh_token == "offline"
}

pub(super) async fn active_offline_account() -> super::Result<Option<uuid::Uuid>>
{
    let selected = theseus::minecraft_auth::get_default_user().await?;
    Ok(theseus::minecraft_auth::users()
        .await?
        .into_iter()
        .find(|account| {
            Some(account.offline_profile.id) == selected
                && !account.needs_reauth
                && is_offline(&account.access_token, &account.refresh_token)
        })
        .map(|account| account.offline_profile.id))
}

fn offline_skin_hash(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn offline_saved_dir(id: uuid::Uuid) -> super::Result<PathBuf> {
    let directories = theseus::data::DirectoryInfo::global_handle_if_ready()
        .ok_or("Launcher data directory is unavailable")?;
    Ok(directories
        .settings_dir
        .join("offline-skins")
        .join(format!("{id}-saved")))
}

fn save_offline_copy(
    id: uuid::Uuid,
    bytes: &[u8],
    slim: bool,
) -> super::Result<String> {
    let variant = if slim { "slim" } else { "classic" };
    let key = format!("{}.{variant}", offline_skin_hash(bytes));
    let dir = offline_saved_dir(id)?;
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(format!("{key}.png"));
    if !target.exists() {
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(bytes)?;
        file.persist(target)?;
    }
    Ok(key)
}

fn skin_file(id: uuid::Uuid) -> super::Result<PathBuf> {
    let directories = theseus::data::DirectoryInfo::global_handle_if_ready()
        .ok_or("Launcher data directory is unavailable")?;
    Ok(directories
        .settings_dir
        .join("offline-skins")
        .join(id.to_string()))
}

async fn offline_skin_async(id: uuid::Uuid) -> super::Result<Option<(Vec<u8>, bool)>> {
    let file = skin_file(id)?;
    match tokio::fs::read(file).await {
        Ok(mut bytes) => {
            let slim = bytes.pop().ok_or("Offline skin is empty")? == 1;
            Ok(Some((bytes, slim)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) async fn save_offline(
    id: uuid::Uuid,
    bytes: Vec<u8>,
    slim: bool,
) -> super::Result<()> {
    tokio::task::spawn_blocking(move || save_offline_sync(id, &bytes, slim))
        .await
        .map_err(|err| format!("Skin task failed: {err}"))?
}

fn save_offline_sync(
    id: uuid::Uuid,
    bytes: &[u8],
    slim: bool,
) -> super::Result<()> {
    decode_texture(bytes)?;
    let path = skin_file(id)?;
    let parent = path
        .parent()
        .ok_or("Offline skin directory is unavailable")?;
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.write_all(&[u8::from(slim)])?;
    file.persist(path)?;
    save_offline_copy(id, bytes, slim)?;
    Ok(())
}

pub(super) async fn reset_offline(id: uuid::Uuid) -> super::Result<()> {
    match tokio::fs::remove_file(skin_file(id)?).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(super) async fn offline_avatar(id: uuid::Uuid) -> super::Result<Option<String>> {
    let Some((png, _)) = offline_skin_async(id).await? else {
        return Ok(None);
    };
    tokio::task::spawn_blocking(move || avatar_png(&png).map(Some))
        .await
        .map_err(|err| format!("Skin task failed: {err}"))?
}

fn avatar_png(png: &[u8]) -> super::Result<String> {
    let atlas = decode_texture(png)?;
    let mut face = imageops::crop_imm(&atlas, 8, 8, 8, 8).to_image();
    let hat = imageops::crop_imm(&atlas, 40, 8, 8, 8);
    imageops::overlay(&mut face, &*hat, 0, 0);
    let mut output = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(imageops::resize(
        &face,
        48,
        48,
        imageops::FilterType::Nearest,
    ))
    .write_to(&mut output, ImageFormat::Png)?;
    Ok(STANDARD.encode(output.into_inner()))
}

fn is_valid_offline_texture_key(texture_key: &str) -> bool {
    let Some((hex, variant)) = texture_key.split_once('.') else {
        return false;
    };
    !hex.is_empty()
        && hex.len() <= 64
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && matches!(variant, "classic" | "slim")
}

fn offline_saved_skin_path(
    id: uuid::Uuid,
    texture_key: &str,
) -> super::Result<PathBuf> {
    if !is_valid_offline_texture_key(texture_key) {
        return Err("Некоректний ключ скіна.".into());
    }
    let dir = offline_saved_dir(id)?;
    let path = dir.join(format!("{texture_key}.png"));
    if path.parent() != Some(dir.as_path()) {
        return Err("Некоректний ключ скіна.".into());
    }
    Ok(path)
}

pub(super) async fn library() -> super::Result<Value> {
    if let Some(id) = active_offline_account().await? {
        let current = offline_skin_async(id).await?;
        return tokio::task::spawn_blocking(move || -> super::Result<Value> {
            let active_key = match current {
                Some((bytes, slim)) => Some(save_offline_copy(id, &bytes, slim)?),
                None => None,
            };
            let dir = offline_saved_dir(id)?;
            let mut files = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|ext| ext.to_str()) == Some("png") {
                        let modified = entry
                            .metadata()
                            .ok()
                            .and_then(|meta| meta.modified().ok())
                            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                        files.push((modified, path));
                    }
                }
            }
            files.sort_by(|a, b| b.0.cmp(&a.0));
            let mut saved_skins = Vec::new();
            for (_, path) in files {
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if !is_valid_offline_texture_key(stem) {
                    continue;
                }
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                let Ok(atlas) = decode_texture(&bytes) else {
                    continue;
                };
                let slim = stem.ends_with(".slim");
                let variant = if slim { "slim" } else { "classic" };
                saved_skins.push(json!({
                    "texture_key": stem,
                    "name": Value::Null,
                    "section": Value::Null,
                    "variant": variant,
                    "cape_id": Value::Null,
                    "source": "custom",
                    "is_equipped": active_key.as_deref() == Some(stem),
                    "preview": render_preview_from_atlas(&atlas, slim).ok(),
                    "texture": STANDARD.encode(&bytes),
                }));
            }
            Ok(json!({ "online": false, "skins": saved_skins, "capes": [] }))
        })
        .await
        .map_err(|err| format!("Offline skin library task failed: {err}"))?;
    }
    let skins = Box::pin(minecraft_skins::get_available_skins()).await?;
    let capes = Box::pin(minecraft_skins::get_available_capes()).await?;

    let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
    let mut skin_set = tokio::task::JoinSet::new();
    for (idx, skin) in skins.iter().enumerate() {
        let url = skin.texture.as_ref().clone();
        let slim = matches!(skin.variant, MinecraftSkinVariant::Slim);
        let permit_sem = semaphore.clone();
        skin_set.spawn(async move {
            let Ok(_permit) = permit_sem.acquire_owned().await else {
                return (idx, None, None);
            };
            let resolved = tokio::time::timeout(
                std::time::Duration::from_secs(4),
                Box::pin(minecraft_skins::normalize_skin_texture(&UrlOrBlob::Url(url))),
            )
            .await
            .ok()
            .and_then(|res| res.ok());
            let (preview, texture) = match resolved {
                Some(bytes) => tokio::task::spawn_blocking(move || {
                    let preview_b64 = render_preview_png(&bytes, slim).ok();
                    let tex_b64 = Some(STANDARD.encode(&bytes));
                    (preview_b64, tex_b64)
                })
                .await
                .unwrap_or((None, None)),
                None => (None, None),
            };
            (idx, preview, texture)
        });
    }
    let mut skin_media = vec![(None::<String>, None::<String>); skins.len()];
    while let Some(res) = skin_set.join_next().await {
        if let Ok((idx, preview, texture)) = res {
            skin_media[idx] = (preview, texture);
        }
    }

    let mut cape_set = tokio::task::JoinSet::new();
    for (idx, cape) in capes.iter().enumerate() {
        let url = cape.texture.as_ref().clone();
        let permit_sem = semaphore.clone();
        cape_set.spawn(async move {
            let Ok(_permit) = permit_sem.acquire_owned().await else {
                return (idx, None, None);
            };
            let (preview, texture) = match fetch_texture_bytes(&url).await {
                Some(bytes) => tokio::task::spawn_blocking(move || {
                    let preview_b64 = render_cape_preview_png(&bytes).ok();
                    let tex_b64 = Some(STANDARD.encode(&bytes));
                    (preview_b64, tex_b64)
                })
                .await
                .unwrap_or((None, None)),
                None => (None, None),
            };
            (idx, preview, texture)
        });
    }
    let mut cape_media = vec![(None::<String>, None::<String>); capes.len()];
    while let Some(res) = cape_set.join_next().await {
        if let Ok((idx, preview, texture)) = res {
            cape_media[idx] = (preview, texture);
        }
    }

    Ok(json!({
        "online": true,
        "skins": skins.into_iter().enumerate().map(|(idx, skin)| json!({
            "texture_key": skin.texture_key,
            "name": skin.name,
            "section": skin.section,
            "variant": skin.variant,
            "cape_id": skin.cape_id,
            "source": skin.source,
            "is_equipped": skin.is_equipped,
            "preview": skin_media[idx].0,
            "texture": skin_media[idx].1,
        })).collect::<Vec<_>>(),
        "capes": capes.into_iter().enumerate().map(|(idx, cape)| json!({
            "id": cape.id,
            "name": cape.name,
            "is_equipped": cape.is_equipped,
            "preview": cape_media[idx].0,
            "texture": cape_media[idx].1,
        })).collect::<Vec<_>>(),
    }))
}

pub(super) async fn equip(
    texture_key: &str,
    cape_id: Option<uuid::Uuid>,
) -> super::Result<()> {
    if let Some(id) = active_offline_account().await? {
        let path = offline_saved_skin_path(id, texture_key)?;
        let bytes = tokio::fs::read(&path).await.map_err(|_| "Скін не знайдено.")?;
        let slim = texture_key.ends_with(".slim");
        save_offline(id, bytes, slim).await?;
        return Ok(());
    }
    let mut skin = Box::pin(minecraft_skins::get_available_skins())
        .await?
        .into_iter()
        .find(|skin| skin.texture_key.as_ref() == texture_key)
        .ok_or("Скін не знайдено.")?;
    if cape_id.is_some() {
        skin.cape_id = cape_id;
    }
    Box::pin(minecraft_skins::equip_skin(skin)).await?;
    Box::pin(minecraft_skins::flush_pending_skin_change()).await?;
    Ok(())
}

pub(super) async fn remove(texture_key: &str) -> super::Result<()> {
    if let Some(id) = active_offline_account().await? {
        let path = offline_saved_skin_path(id, texture_key)?;
        match tokio::fs::remove_file(path).await {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
    let skin = Box::pin(minecraft_skins::get_available_skins())
        .await?
        .into_iter()
        .find(|skin| {
            skin.texture_key.as_ref() == texture_key
                && matches!(skin.source, minecraft_skins::SkinSource::Custom)
        })
        .ok_or("Цей скін не можна видалити.")?;
    Box::pin(minecraft_skins::remove_custom_skin(skin)).await?;
    Ok(())
}

pub(super) async fn equip_cape(cape_id: Option<uuid::Uuid>) -> super::Result<()> {
    let mut skin = Box::pin(minecraft_skins::get_available_skins())
        .await?
        .into_iter()
        .find(|skin| skin.is_equipped)
        .ok_or("Активний скін не знайдено.")?;
    skin.cape_id = cape_id;
    Box::pin(minecraft_skins::equip_skin(skin)).await?;
    Box::pin(minecraft_skins::flush_pending_skin_change()).await?;
    Ok(())
}
