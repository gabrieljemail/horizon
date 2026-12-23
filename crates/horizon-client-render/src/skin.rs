//! A replacement painter for GUI atlas sprites, asked as the atlas is packed.

use std::sync::OnceLock;

/// Where an options row puts its controls, each `[x from the centre, y from
/// the row's top, width]`, and how far down the next row starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowPlace {
    pub height: f32,
    pub cells: [[f32; 3]; 2],
}

impl RowPlace {
    pub const BIG: Self = Self {
        height: 25.0,
        cells: [[-155.0, 2.0, 310.0], [0.0; 3]],
    };
    pub const PAIR: Self = Self {
        height: 25.0,
        cells: [[-155.0, 2.0, 150.0], [5.0, 2.0, 150.0]],
    };
}

/// A replacement layout for options rows; `pair` is a two-control row.
pub type Rows = fn(pair: bool) -> Option<RowPlace>;

static ROWS: OnceLock<Rows> = OnceLock::new();

pub fn set_rows(rows: Rows) {
    let _ = ROWS.set(rows);
}

pub(crate) fn row(pair: bool) -> RowPlace {
    let built_in = if pair { RowPlace::PAIR } else { RowPlace::BIG };
    ROWS.get().and_then(|rows| rows(pair)).unwrap_or(built_in)
}

/// RGBA pixels of `width * height` for the sprite called `name`, or `None` to
/// keep the pack's texture.
pub type Skin = fn(name: &str, width: u32, height: u32) -> Option<Vec<u8>>;

static SKIN: OnceLock<Skin> = OnceLock::new();

/// A TrueType font to draw the default font with: the file's bytes and the
/// settings of a `ttf` provider (`size`, `oversample`, `shift`, `filter`).
pub type TtfFont = fn() -> Option<(Vec<u8>, serde_json::Value)>;

static FONT: OnceLock<TtfFont> = OnceLock::new();

pub fn set_font(font: TtfFont) {
    let _ = FONT.set(font);
}

pub(crate) fn font() -> Option<(Vec<u8>, serde_json::Value)> {
    FONT.get().and_then(|font| font())
}

pub fn set(skin: Skin) {
    let _ = SKIN.set(skin);
}

pub(crate) fn get() -> Option<Skin> {
    SKIN.get().copied()
}
