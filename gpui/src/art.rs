//! Вбудовані зображення для збірок і світів, які не мають власних.

use std::sync::Arc;

use gpui_kit::*;

use crate::theme::{CRYSTAL, DUSK, EMBER, MEADOW, Palette};

/// Відношення висоти великої сцени до її ширини.
pub const RATIO: f32 = 520. / 1204.;

pub struct Look {
    pub palette: Palette,
    /// Знизу сцена вже розчинена в прозорість, тож пасує до будь-якої теми.
    pub scene: ImageSource,
    pub thumb: ImageSource,
}

pub struct Art {
    pub looks: [Look; 4],
    worlds: [ImageSource; 6],
}

macro_rules! embed {
    ($format:ident, $($file:literal),+) => {
        ImageSource::from(Arc::new(Image::from_bytes(
            ImageFormat::$format,
            include_bytes!(concat!("../assets/covers/", $($file),+)).to_vec(),
        )))
    };
}

macro_rules! look {
    ($palette:ident, $name:literal) => {
        Look {
            palette: $palette,
            scene: embed!(Png, $name, ".png"),
            thumb: embed!(Jpeg, $name, "-thumb.jpg"),
        }
    };
}

macro_rules! worlds {
    ($($name:literal),+) => { [$(embed!(Jpeg, "world-", $name, ".jpg")),+] };
}

impl Art {
    pub fn load() -> Self {
        Self {
            looks: [
                look!(EMBER, "survival"),
                look!(DUSK, "techno"),
                look!(CRYSTAL, "magic"),
                look!(MEADOW, "vanilla"),
            ],
            worlds: worlds!("lake", "forest", "factory", "islands", "portal", "flat"),
        }
    }

    pub fn look_for(&self, instance_id: &str) -> usize {
        pick(instance_id, self.looks.len())
    }

    pub fn world_for(&self, world_id: &str) -> ImageSource {
        self.worlds[pick(world_id, self.worlds.len())].clone()
    }
}

/// FNV-1a: той самий ідентифікатор завжди дає той самий малюнок, навіть після оновлення Rust.
fn pick(id: &str, count: usize) -> usize {
    let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    // Схожі рядки дають схожі FNV-суми, тому біти треба ще перемішати (фінал MurmurHash3).
    let mixed = (hash ^ (hash >> 33)).wrapping_mul(0xff51_afd7_ed55_8ccd);
    ((mixed ^ (mixed >> 33)) % count as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn the_same_id_always_gets_the_same_picture() {
        assert_eq!(pick("instance-1", 4), pick("instance-1", 4));
        let used: std::collections::HashSet<_> = (0..64)
            .map(|index| pick(&format!("id-{index}"), 4))
            .collect();
        assert_eq!(used.len(), 4);
    }
}
