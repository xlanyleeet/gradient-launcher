//! Кольори. Кожна збірка має власну палітру, нова тема = ще одна константа.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

#[derive(Clone, Copy)]
pub struct Palette {
    /// Три кольори градієнта вікна.
    pub gradient: [u32; 3],
    pub sidebar: u32,
    pub selected: u32,
    pub muted: u32,
    pub line: u32,
    pub accent: u32,
    pub on_accent: u32,
    /// Сила тіні під назвою: на світлій сцені потрібна темніша.
    pub shade: f32,
}

pub const TEXT: u32 = 0xFFFFFF;
const ERROR: u32 = 0xE5484D;

pub const EMBER: Palette = Palette {
    gradient: [0x4A2013, 0x26110C, 0x120907],
    sidebar: 0x190C08,
    selected: 0xFF8A2B,
    muted: 0xD9AB93,
    line: 0xE9A37C,
    accent: 0xFF8A2B,
    on_accent: 0x200A00,
    shade: 0.2,
};

pub const DUSK: Palette = Palette {
    gradient: [0x2B3352, 0x171A2E, 0x0B0C17],
    sidebar: 0x0E1020,
    selected: 0xFFB45C,
    muted: 0xA9B2D0,
    line: 0x94A3D4,
    accent: 0xFFB45C,
    on_accent: 0x221000,
    shade: 0.2,
};

pub const CRYSTAL: Palette = Palette {
    gradient: [0x38205E, 0x1C1236, 0x0D091B],
    sidebar: 0x110A22,
    selected: 0xA779FF,
    muted: 0xB9A6DC,
    line: 0xB79BE8,
    accent: 0xB48CFF,
    on_accent: 0x14062E,
    shade: 0.2,
};

pub const MEADOW: Palette = Palette {
    gradient: [0x1D4A4A, 0x102A2C, 0x081516],
    sidebar: 0x0A1B1C,
    selected: 0x7FD069,
    muted: 0xA3C4BF,
    line: 0x8CC4B8,
    accent: 0x7FD069,
    on_accent: 0x071A04,
    shade: 0.5,
};

/// Колір із прозорістю.
pub fn tone(color: u32, alpha: f32) -> Hsla {
    Hsla::from(rgb(color)).opacity(alpha)
}

/// Кнопки заголовка вікна малює GPUI Kit, тому їхні кольори задано тут.
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let theme = Theme::global_mut(cx);
    theme.foreground = rgb(TEXT).into();
    theme.secondary_hover = tone(TEXT, 0.14);
    theme.secondary_active = tone(TEXT, 0.22);
    theme.danger = rgb(ERROR).into();
    // Описи проєктів.
    theme.link = rgb(TEXT).into();
    theme.border = tone(TEXT, 0.16);
    theme.muted = tone(TEXT, 0.08);
    theme.muted_foreground = tone(TEXT, 0.7);
    // Повзунок і перемикач у налаштуваннях.
    theme.tokens.slider_bar = tone(TEXT, 0.85).into();
    theme.tokens.slider_thumb = tone(TEXT, 1.).into();
    theme.tokens.switch_thumb = tone(TEXT, 1.).into();
    theme.table_head = tone(TEXT, 0.08);
    theme.table_head_foreground = rgb(TEXT).into();
}
