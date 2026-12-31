//! Вбудована сторінка для вікна входу. Поки що є лише на Windows (WebView2); на macOS і Linux
//! `WebView::open` повертає помилку, і лаунчер пропонує вхід у браузері.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::WebView;

#[cfg(not(windows))]
mod missing;
#[cfg(not(windows))]
pub use self::missing::WebView;

use crate::login_page::Refusal;

/// Що сталося зі сторінкою. Без `Debug`: тут може бути код входу.
pub enum PageEvent {
    /// Почався перехід на цей вузол.
    Opening(String),
    Shown,
    /// Немає зв'язку із сервером Microsoft.
    Offline,
    /// Сторінка сама спробувала піти на сторонній вузол.
    Strayed(String),
    /// Людина натиснула стороннє посилання.
    Outside(url::Url),
    Finished(Result<String, Refusal>),
    Broken,
}
