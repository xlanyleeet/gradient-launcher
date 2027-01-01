//! Вбудована сторінка для вікна входу: WebView2 на Windows, WKWebView на macOS. На Linux
//! спільного системного компонента немає, тому `WebView::open` повертає помилку, і лаунчер
//! пропонує вхід у браузері.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::WebView;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::WebView;

#[cfg(not(any(windows, target_os = "macos")))]
mod missing;
#[cfg(not(any(windows, target_os = "macos")))]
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
