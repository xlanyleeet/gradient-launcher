use gpui_kit::{Bounds, Pixels, Window};

use super::PageEvent;
use crate::login_page::Guard;

pub struct WebView;

impl WebView {
    pub fn open(
        _: &Window,
        _: &str,
        _: Guard,
        _: async_channel::Sender<PageEvent>,
    ) -> Result<Self, String> {
        Err("На цій системі вбудованої сторінки ще немає.".to_owned())
    }

    pub fn place(&self, _: Bounds<Pixels>, _: f32) {}
    pub fn show(&self, _: bool) {}
    pub fn focus(&self) {}
    pub fn reload(&self) {}
}
