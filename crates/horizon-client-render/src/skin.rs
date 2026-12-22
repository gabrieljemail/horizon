//! A replacement painter for GUI atlas sprites, asked as the atlas is packed.

use std::sync::OnceLock;

/// RGBA pixels of `width * height` for the sprite called `name`, or `None` to
/// keep the pack's texture.
pub type Skin = fn(name: &str, width: u32, height: u32) -> Option<Vec<u8>>;

static SKIN: OnceLock<Skin> = OnceLock::new();

pub fn set(skin: Skin) {
    let _ = SKIN.set(skin);
}

pub(crate) fn get() -> Option<Skin> {
    SKIN.get().copied()
}
