//! Sunray's look: Pincel paints the GUI widgets every screen draws from the
//! XML in `assets/sunray/ui`, and the main menu in Volcano Client's style, at the rects the title screen already computes, so clicks,
//! keyboard, controller and narrator behave as before.

use crate::hud::dynamic_textures::{DynamicTextureCommand, DynamicTextureGpuStore};
use crate::hud::{Blend, HudBatch, Rect};
use pincel_core::canvas::Canvas;
use pincel_core::element::{Image, register_image};
use pincel_core::style::Color;
use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// Off until the game turns it on, so the vanilla title tests are unchanged.
pub static ENABLED: AtomicBool = AtomicBool::new(false);

/// Far from the handles mods' dynamic textures count up from.
const HANDLE: u32 = u32::MAX - 1;

pub(super) struct MenuButton {
    pub rect: [f32; 3],
    pub label: String,
    pub icon: Option<&'static str>,
    pub enabled: bool,
    pub hover: bool,
}

#[derive(Default)]
struct Layer {
    canvas: Option<Canvas>,
    /// The layout `pixels` was painted from.
    source: String,
    size: [u32; 2],
    pixels: Vec<u8>,
    store: Option<Arc<Mutex<DynamicTextureGpuStore>>>,
}

thread_local! {
    static LAYER: RefCell<Layer> = RefCell::default();
}

fn register_icons() {
    let icons: [(&str, &[u8]); 5] = [
        ("logo", include_bytes!("../../assets/sunray/logo_large.png")),
        ("user", include_bytes!("../../assets/sunray/user.png")),
        ("users", include_bytes!("../../assets/sunray/users.png")),
        ("wrench", include_bytes!("../../assets/sunray/wrench.png")),
        (
            "quit",
            include_bytes!("../../assets/sunray/right-from-bracket.png"),
        ),
    ];
    for (name, bytes) in icons {
        match decode(bytes) {
            Some(image) => register_image(&format!("sunray:{name}"), image),
            None => log::warn!("Sunray: icon {name} did not decode"),
        }
    }
}

fn decode(bytes: &[u8]) -> Option<Image> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut data = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut data).ok()?;
    data.truncate(info.buffer_size());
    let data = match info.color_type {
        png::ColorType::Rgba => data,
        png::ColorType::GrayscaleAlpha => data
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        _ => return None,
    };
    Image::from_rgba(info.width, info.height, data)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The layout called `name`: the file in `ui/` beside the executable when
/// there is one, so it can be restyled without a rebuild, else the built-in one.
fn template(name: &str) -> String {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("ui").join(format!("{name}.xml"))));
    if let Some(Ok(text)) = beside.map(std::fs::read_to_string) {
        return text;
    }
    macro_rules! built_in {
        ($($file:literal),*) => {
            match name {
                $($file => include_str!(concat!("../../assets/sunray/ui/", $file, ".xml")),)*
                _ => "<Canvas/>",
            }
        };
    }
    built_in!(
        "menu", "menu_button", "button", "button_highlighted", "button_disabled", "slider",
        "slider_highlighted", "slider_handle", "slider_handle_highlighted", "text_field",
        "text_field_highlighted", "scroller", "scroller_background", "menu_background",
        "inworld_menu_background", "hotbar", "hotbar_selection"
    )
    .to_owned()
}

/// The GUI atlas sprites Pincel paints, with their width in GUI units. Every
/// screen draws its widgets from these.
const SKIN: [(&str, u32); 15] = [
    ("gui/sprites/widget/button", 200),
    ("gui/sprites/widget/button_highlighted", 200),
    ("gui/sprites/widget/button_disabled", 200),
    ("gui/sprites/widget/slider", 200),
    ("gui/sprites/widget/slider_highlighted", 200),
    ("gui/sprites/widget/slider_handle", 8),
    ("gui/sprites/widget/slider_handle_highlighted", 8),
    ("gui/sprites/widget/text_field", 200),
    ("gui/sprites/widget/text_field_highlighted", 200),
    ("gui/sprites/widget/scroller", 6),
    ("gui/sprites/widget/scroller_background", 6),
    ("gui/menu_background", 16),
    ("gui/inworld_menu_background", 16),
    ("gui/sprites/hud/hotbar", 182),
    ("gui/sprites/hud/hotbar_selection", 24),
];

/// The pixels for atlas sprite `name` at `width` by `height`, if Pincel paints it.
fn skin(name: &str, width: u32, height: u32) -> Option<Vec<u8>> {
    let &(_, gui_width) = SKIN.iter().find(|(sprite, _)| *sprite == name)?;
    let source = template(name.rsplit('/').next()?);
    let scale = width as f32 / gui_width as f32;
    paint(&mut Canvas::new(), &source, [width, height], scale)
        .map_err(|error| log::warn!("Sunray: {name} layout failed: {error}"))
        .ok()
}

/// Turns Sunray's look on. Call before the GUI atlas is packed.
pub fn install() {
    ENABLED.store(true, std::sync::atomic::Ordering::Relaxed);
    horizon_client_render::skin::set(skin);
}

/// The menu as Pincel XML, in GUI units.
fn layout(width: f32, splash: Option<&str>, buttons: &[MenuButton]) -> String {
    let button_template = template("menu_button");
    let rows: String = buttons
        .iter()
        .map(|button| {
            let [x, y, w] = button.rect;
            let (background, border, foreground) = match (button.enabled, button.hover) {
                (false, _) => ("#161616", "#2c2c2c", "#666666"),
                (true, false) => ("#1e1e1e", "#464646", "#b9b9b9"),
                (true, true) => ("#262626", "#f97636", "#ffffff"),
            };
            let icon = button.icon.map_or_else(String::new, |icon| {
                format!(r#"<Image src="sunray:{icon}" width="10" height="10" imageFilter="smooth"/>"#)
            });
            button_template
                .replace("{x}", &x.to_string())
                .replace("{y}", &y.to_string())
                .replace("{w}", &w.to_string())
                .replace("{background}", background)
                .replace("{border}", border)
                .replace("{foreground}", foreground)
                .replace("{icon}", &icon)
                .replace("{label}", &escape(&button.label))
        })
        .collect();
    // `{buttons}` first: a label or splash may itself hold a brace.
    template("menu")
        .replace("{width}", &width.to_string())
        .replace("{splash}", &escape(splash.unwrap_or_default()))
        .replace("{buttons}", &rows)
}

/// Rasterizes `source` at `size` pixels, with straight alpha for the GUI blend.
fn paint(
    canvas: &mut Canvas,
    source: &str,
    size: [u32; 2],
    scale: f32,
) -> Result<Vec<u8>, String> {
    canvas.width = size[0];
    canvas.height = size[1];
    canvas.scale = scale;
    canvas.background = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0.0,
    };
    canvas
        .load_xml(source, Path::new("."))
        .map_err(|error| error.to_string())?;
    let mut pixels = canvas.draw().data.clone();
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    Ok(pixels)
}

/// Draws the menu as one screen-sized quad. False if Pincel could not, so the
/// caller draws the vanilla title instead.
pub(super) fn draw(batch: &mut HudBatch, splash: Option<&str>, buttons: &[MenuButton]) -> bool {
    let (width, height, scale) = (batch.width, batch.height, batch.scale);
    let size = [
        (width * scale).round() as u32,
        (height * scale).round() as u32,
    ];
    if size[0] == 0 || size[1] == 0 {
        return false;
    }
    LAYER.with_borrow_mut(|layer| {
        let source = layout(width, splash, buttons);
        let changed = layer.source != source || layer.size != size;
        if changed {
            let canvas = layer.canvas.get_or_insert_with(|| {
                register_icons();
                Canvas::new()
            });
            match paint(canvas, &source, size, scale) {
                Ok(pixels) => layer.pixels = pixels,
                Err(error) => {
                    log::warn!("Sunray: menu layout failed: {error}");
                    return false;
                }
            }
            layer.source = source;
            layer.size = size;
        }
        let store = match &batch.dynamic_store {
            Some(store) => Arc::clone(store),
            None => Arc::clone(layer.store.get_or_insert_default()),
        };
        // A new or reset store (another renderer, a lost device) has no copy.
        let missing = !store.lock().unwrap().holds(HANDLE);
        if changed || missing {
            batch.dynamic_commands.push(DynamicTextureCommand::Update {
                handle: HANDLE,
                size,
                pixels: layer.pixels.clone(),
            });
        }
        batch.dynamic_store = Some(store);
        let start = batch.vertices.len();
        let whole = Rect {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
            w: size[0],
            h: size[1],
        };
        batch.rect_uv(0.0, 0.0, width, height, whole, u32::MAX);
        batch.blend_since(start, Blend::DynamicTexture(HANDLE));
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_paints_a_button_where_the_title_put_it() {
        register_icons();
        let buttons = [MenuButton {
            rect: [113.0, 108.0, 200.0],
            label: "Singleplayer <&>".into(),
            icon: Some("user"),
            enabled: true,
            hover: false,
        }];
        let source = layout(427.0, Some("Now in $unray!"), &buttons);
        let size = [1281, 720];
        let pixels = paint(&mut Canvas::new(), &source, size, 3.0).unwrap();
        let at = |x: usize, y: usize| &pixels[(y * size[0] as usize + x) * 4..][..4];
        assert_eq!(at(3 * 120, 3 * 118), [30, 30, 30, 255]);
        assert_eq!(at(3, 3)[3], 140, "the dim layer around it");
        for (sprite, gui_width) in SKIN {
            let height = if gui_width == 200 { 20 } else { 24 };
            let painted = skin(sprite, gui_width, height).expect(sprite);
            assert!(painted.chunks_exact(4).any(|p| p[3] != 0), "{sprite} is empty");
        }
        let normal = skin("gui/sprites/widget/button", 200, 20).unwrap();
        assert_eq!(normal[(10 * 200 + 100) * 4..][..4], [30, 30, 30, 255]);
        if let Ok(path) = std::env::var("SUNRAY_PREVIEW") {
            let file = std::fs::File::create(path).unwrap();
            let mut encoder = png::Encoder::new(file, size[0], size[1]);
            encoder.set_color(png::ColorType::Rgba);
            encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        }
    }
}
