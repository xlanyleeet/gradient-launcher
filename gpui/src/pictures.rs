//! Зменшені картинки з мережі та диска. GPUI не згладжує сильно зменшених зображень, тож вони
//! одразу приводяться до потрібного розміру, а в пам'яті лишаються тільки нещодавно показані.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use gpui_kit::RenderImage;
use image::imageops::FilterType;
use image::{DynamicImage, Frame};
use tokio::sync::Semaphore;

use crate::art;

const LIMIT: usize = 260;
const MAX_BYTES: usize = 24 * 1024 * 1024;
/// Знімки у високій роздільній здатності бувають великими.
const MAX_FILE: u64 = 128 * 1024 * 1024;
/// Після помилки не завантажуємо ту саму картинку на кожному кадрі.
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Source {
    Url(String),
    File(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fit {
    /// Заповнити прямокутник, обрізавши зайве.
    Cover(u32, u32),
    /// Вмістити повністю.
    Within(u32, u32),
    /// Сцена за заголовком: знизу розчиняється, щоб текст читався.
    Scene,
}

pub type Key = (Source, Fit);

enum State {
    Loading,
    Ready(Arc<RenderImage>),
    Failed(Instant),
}

struct Entry {
    state: State,
    used: Cell<u64>,
}

#[derive(Default)]
pub struct Pictures {
    entries: HashMap<Key, Entry>,
    clock: Cell<u64>,
}

impl Pictures {
    fn tick(&self) -> u64 {
        self.clock.set(self.clock.get() + 1);
        self.clock.get()
    }

    pub fn get(&self, key: &Key) -> Option<Arc<RenderImage>> {
        let entry = self.entries.get(key)?;
        entry.used.set(self.tick());
        match &entry.state {
            State::Ready(image) => Some(image.clone()),
            _ => None,
        }
    }

    pub fn is_failed(&self, key: &Key) -> bool {
        self.entries
            .get(key)
            .is_some_and(|entry| matches!(entry.state, State::Failed(_)))
    }

    /// `true`, якщо картинку треба почати завантажувати.
    pub fn start(&mut self, key: &Key) -> bool {
        let known = self
            .entries
            .get(key)
            .is_some_and(|entry| match entry.state {
                State::Failed(when) => when.elapsed() < RETRY,
                _ => true,
            });
        if !known {
            let used = Cell::new(self.tick());
            let state = State::Loading;
            self.entries.insert(key.clone(), Entry { state, used });
        }
        !known
    }

    /// Зберігає картинку й повертає ті, які треба прибрати з відеопам'яті.
    pub fn finish(&mut self, key: Key, image: Option<RenderImage>) -> Vec<Arc<RenderImage>> {
        let state = match image {
            Some(image) => State::Ready(Arc::new(image)),
            None => State::Failed(Instant::now()),
        };
        let used = Cell::new(self.tick());
        self.entries.insert(key, Entry { state, used });
        let mut dropped = Vec::new();
        while self.entries.len() > LIMIT {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| !matches!(entry.state, State::Loading))
                .min_by_key(|(_, entry)| entry.used.get())
                .map(|(key, _)| key.clone());
            let Some(entry) = oldest.and_then(|key| self.entries.remove(&key)) else {
                break;
            };
            if let State::Ready(image) = entry.state {
                dropped.push(image);
            }
        }
        dropped
    }
}

/// Виконується в середовищі tokio.
pub async fn load((source, fit): Key) -> Option<RenderImage> {
    static SLOTS: Semaphore = Semaphore::const_new(6);
    let _slot = SLOTS.acquire().await.ok()?;
    let bytes = match source {
        Source::Url(url) => download(&url).await?,
        Source::File(path) => read(&path).await?,
    };
    tokio::task::spawn_blocking(move || decode(&bytes, fit))
        .await
        .ok()?
}

async fn read(path: &Path) -> Option<Vec<u8>> {
    let size = tokio::fs::metadata(path).await.ok()?.len();
    if size > MAX_FILE {
        return None;
    }
    tokio::fs::read(path).await.ok()
}

/// Картинки проєктів лежать лише на серверах Modrinth і CurseForge.
fn is_trusted(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some_and(|host| {
                ["modrinth.com", "forgecdn.net"].iter().any(|site| {
                    host.strip_suffix(site)
                        .is_some_and(|sub| sub.ends_with('.'))
                })
            })
    })
}

async fn download(url: &str) -> Option<Vec<u8>> {
    static CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
        reqwest::Client::builder()
            .user_agent(concat!("Gradient-Native-GPUI/", env!("CARGO_PKG_VERSION")))
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .ok()
    });
    if !is_trusted(url) {
        return None;
    }
    let mut response = CLIENT.as_ref()?.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

fn decode(bytes: &[u8], fit: Fit) -> Option<RenderImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    Some(render(match fit {
        Fit::Cover(width, height) => image.resize_to_fill(width, height, FilterType::Triangle),
        Fit::Within(width, height) if image.width() > width || image.height() > height => {
            image.resize(width, height, FilterType::Triangle)
        }
        Fit::Within(..) => image,
        Fit::Scene => scene(image),
    }))
}

fn scene(image: DynamicImage) -> DynamicImage {
    const WIDTH: u32 = 1204;
    let height = (WIDTH as f32 * art::RATIO) as u32;
    let mut scene = image
        .resize_to_fill(WIDTH, height, FilterType::Triangle)
        .into_rgba8();
    for (_, y, pixel) in scene.enumerate_pixels_mut() {
        let depth = y as f32 / height as f32;
        // Знімки гри часто яскраві, а поверх них лежать біла назва й кнопки.
        let light = 0.82 - 0.4 * depth;
        for channel in &mut pixel.0[..3] {
            *channel = (f32::from(*channel) * light) as u8;
        }
        let fade = ((1. - depth) / 0.5).clamp(0., 1.);
        let fade = fade * fade * (3. - 2. * fade);
        pixel.0[3] = (f32::from(pixel.0[3]) * fade) as u8;
    }
    scene.into()
}

fn from_base64(encoded: &str) -> Option<DynamicImage> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    image::load_from_memory(&bytes).ok()
}

/// Піксельну картинку збільшуємо без згладжування, щоб краї лишилися чіткими.
pub fn pixel_art(encoded: &str) -> Option<Arc<RenderImage>> {
    let image = from_base64(encoded)?;
    if image.width() > 512 || image.height() > 512 {
        return None;
    }
    let (width, height) = (image.width() * 2, image.height() * 2);
    let image = image.resize_exact(width, height, FilterType::Nearest);
    Some(Arc::new(render(image)))
}

/// У моделі з тонкими руками останні два стовпці правої руки порожні.
pub fn has_slim_arms(encoded: &str) -> bool {
    from_base64(encoded).is_some_and(|skin| {
        let skin = skin.into_rgba8();
        skin.dimensions() == (64, 64)
            && (54..56).all(|x| (20..32).all(|y| skin.get_pixel(x, y).0[3] == 0))
    })
}

pub fn render(image: DynamicImage) -> RenderImage {
    let mut pixels = image.into_rgba8();
    // GPUI чекає на порядок BGRA.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    RenderImage::new(vec![Frame::new(pixels)])
}

#[cfg(test)]
mod tests {
    use image::GenericImageView as _;

    use super::*;

    #[test]
    fn only_catalogue_servers_are_trusted() {
        assert!(is_trusted("https://cdn.modrinth.com/data/a/icon.webp"));
        assert!(is_trusted("https://media.forgecdn.net/avatars/1.png"));
        assert!(!is_trusted("http://cdn.modrinth.com/data/a/icon.webp"));
        assert!(!is_trusted("https://evilmodrinth.com/icon.png"));
        assert!(!is_trusted("https://cdn.modrinth.com.example.com/icon.png"));
    }

    #[test]
    fn a_scene_dissolves_at_the_bottom() {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            64,
            64,
            image::Rgba([200, 200, 200, 255]),
        ));
        let scene = scene(image);
        assert_eq!(scene.get_pixel(10, 0).0[3], 255);
        assert!(scene.get_pixel(10, scene.height() - 1).0[3] < 5);
    }

    #[test]
    fn old_pictures_are_dropped() {
        let mut pictures = Pictures::default();
        let key = |index: usize| (Source::Url(index.to_string()), Fit::Scene);
        for index in 0..=LIMIT {
            assert!(pictures.start(&key(index)));
            let dropped = pictures.finish(key(index), Some(render(DynamicImage::new_rgba8(1, 1))));
            assert_eq!(dropped.len(), usize::from(index == LIMIT));
        }
        assert!(pictures.get(&key(0)).is_none());
        assert!(pictures.get(&key(LIMIT)).is_some());
        assert!(!pictures.start(&key(LIMIT)));
    }
}
