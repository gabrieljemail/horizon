//! Pincel-Horizon's look: Pincel paints the GUI widgets every screen draws from the
//! XML in `pincel-ui/`, and the main menu in Volcano Client's style, at the rects the title screen already computes, so clicks,
//! keyboard, controller and narrator behave as before.

use crate::hud::dynamic_textures::{DynamicTextureCommand, DynamicTextureGpuStore};
use crate::hud::{Blend, HudBatch, Rect};
use horizon_client_render::skin::RowPlace;
use pincel_core::canvas::Canvas;
use pincel_core::element::{Element, Image, register_image};
use pincel_core::style::Color;
use std::cell::RefCell;
use std::collections::HashMap;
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
        ("logo", include_bytes!("../../../../pincel-ui/logo_large.png")),
        ("user", include_bytes!("../../../../pincel-ui/user.png")),
        ("users", include_bytes!("../../../../pincel-ui/users.png")),
        ("wrench", include_bytes!("../../../../pincel-ui/wrench.png")),
        (
            "quit",
            include_bytes!("../../../../pincel-ui/right-from-bracket.png"),
        ),
    ];
    for (name, bytes) in icons {
        match decode(bytes) {
            Some(image) => register_image(&format!("sunray:{name}"), image),
            None => log::warn!("Pincel-Horizon: icon {name} did not decode"),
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

/// The layout called `name`: the file in `pincel-ui/` beside the executable when
/// there is one, so it can be restyled without a rebuild, else the built-in one.
fn template(name: &str) -> String {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("pincel-ui").join(format!("{name}.xml"))));
    if let Some(Ok(text)) = beside.map(std::fs::read_to_string) {
        return text;
    }
    macro_rules! built_in {
        ($($file:literal),*) => {
            match name {
                $($file => include_str!(concat!("../../../../pincel-ui/", $file, ".xml")),)*
                _ => "<Canvas/>",
            }
        };
    }
    built_in!(
        "menu", "menu_button", "button", "button_highlighted", "button_disabled", "slider",
        "slider_highlighted", "slider_handle", "slider_handle_highlighted", "text_field",
        "text_field_highlighted", "scroller", "scroller_background", "menu_background",
        "inworld_menu_background", "hotbar", "hotbar_selection", "view_main", "view_select",
        "view_pause", "row_big", "row_pair"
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
        .map_err(|error| log::warn!("Pincel-Horizon: {name} layout failed: {error}"))
        .ok()
}

/// Turns Pincel-Horizon's look on. Call before the GUI atlas is packed.
pub fn install() {
    ENABLED.store(true, std::sync::atomic::Ordering::Relaxed);
    horizon_client_render::skin::set(skin);
    horizon_client_render::skin::set_rows(rows);
    horizon_client_render::skin::set_font(default_font);
}

/// `pincel-ui/<name>` beside the executable.
fn beside(name: &str) -> Option<std::path::PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("pincel-ui").join(name))
}

/// Inter, from the same collection Volcano Client loads; its first face is Regular.
fn inter() -> Option<Vec<u8>> {
    std::fs::read(beside("Inter.ttc")?).ok()
}

/// Inter for Horizon's own text, sized by `pincel-ui/font.json`.
fn default_font() -> Option<(Vec<u8>, serde_json::Value)> {
    let settings = beside("font.json")
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_else(|| include_str!("../../../../pincel-ui/font.json").to_owned());
    let settings = serde_json::from_str(&settings)
        .map_err(|error| log::warn!("Pincel-Horizon: font.json: {error}"))
        .ok()?;
    Some((inter()?, settings))
}

/// The family Pincel's screens use: Inter when its file is there, else Pincel's own.
fn menu_family() -> &'static str {
    static FAMILY: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    FAMILY.get_or_init(|| {
        let registered = inter().is_some_and(|bytes| {
            pincel_core::font::register_family_collection("Inter", bytes, Some("Inter"))
                .map_err(|error| log::warn!("Pincel-Horizon: Inter: {error}"))
                .is_ok()
        });
        if registered { "Inter" } else { "sans" }
    })
}

/// The options rows as `row_big.xml` and `row_pair.xml` lay them out.
fn rows(pair: bool) -> Option<RowPlace> {
    thread_local! {
        static ROWS: [std::cell::OnceCell<Option<RowPlace>>; 2] = Default::default();
    }
    ROWS.with(|rows| {
        *rows[usize::from(pair)].get_or_init(|| {
            let (view, ids): (_, &[&str]) = if pair {
                ("row_pair", &["row", "a", "b"])
            } else {
                ("row_big", &["row", "a"])
            };
            let size = (400.0, 200.0);
            let mut canvas = load(view, &[], size)?;
            canvas.draw();
            let mut cells = [[0.0; 3]; 2];
            for (cell, id) in cells.iter_mut().zip(&ids[1..]) {
                let rect = canvas.root.find(id)?.rect;
                *cell = [rect.x as f32 - size.0 / 2.0, rect.y as f32, rect.w as f32];
            }
            let height = canvas.root.find("row")?.rect.h as f32;
            (height > 0.0).then_some(RowPlace { height, cells })
        })
    })
}

/// Where `view`'s XML puts each of the widgets `ids`, as `[x, y, width]` in GUI
/// units. Elements the screen has no widget for are hidden. `None` when Pincel-Horizon
/// is off or the XML lacks one of them, so the caller keeps its own layout.
pub fn place(view: &str, vars: &[(&str, f32)], size: (f32, f32), ids: &[&str]) -> Option<Vec<[f32; 3]>> {
    if !ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    thread_local! {
        static PLACED: RefCell<HashMap<String, Option<Vec<[f32; 3]>>>> = RefCell::default();
    }
    let key = format!("{view} {vars:?} {size:?} {ids:?}");
    PLACED.with_borrow_mut(|placed| {
        // Window resizes make new keys; start over rather than grow.
        if placed.len() > 64 {
            placed.clear();
        }
        placed
            .entry(key)
            .or_insert_with(|| lay_out(view, vars, size, ids))
            .clone()
    })
}

fn load(view: &str, vars: &[(&str, f32)], size: (f32, f32)) -> Option<Canvas> {
    let mut source = template(view);
    for (name, value) in vars {
        source = source.replace(&format!("{{{name}}}"), &value.to_string());
    }
    let mut canvas = Canvas::new();
    canvas.width = size.0 as u32;
    canvas.height = size.1 as u32;
    canvas.scale = 1.0;
    if let Err(error) = canvas.load_xml(&source, Path::new(".")) {
        log::warn!("Pincel-Horizon: {view} failed: {error}");
        return None;
    }
    Some(canvas)
}

fn lay_out(view: &str, vars: &[(&str, f32)], size: (f32, f32), ids: &[&str]) -> Option<Vec<[f32; 3]>> {
    let mut canvas = load(view, vars, size)?;
    hide_unused(&mut canvas.root, ids);
    canvas.draw();
    ids.iter()
        .map(|id| {
            let rect = canvas.root.find(id)?.rect;
            (rect.w > 0).then_some([rect.x as f32, rect.y as f32, rect.w as f32])
        })
        .collect()
}

fn hide_unused(element: &mut Element, ids: &[&str]) {
    if !element.id.is_empty() && !ids.contains(&element.id.as_str()) {
        element.style.visible = false;
    }
    for child in &mut element.children {
        hide_unused(child, ids);
    }
    // A row left with nothing in it would still take a gap.
    if !element.children.is_empty() && element.children.iter().all(|c| !c.style.visible) {
        element.style.visible = false;
    }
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
        .replace("{font}", menu_family())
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
                    log::warn!("Pincel-Horizon: menu layout failed: {error}");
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
        assert_eq!(rows(false), Some(RowPlace::BIG));
        assert_eq!(rows(true), Some(RowPlace::PAIR));
        let view_size = (427.0, 240.0);
        let vars = [("width", 426.0), ("top", 108.0)];
        let main = lay_out("view_main", &vars, view_size, &["singleplayer", "options", "quit-game"]).unwrap();
        // Realms, mods and the icons are absent, so their rows close up.
        assert_eq!(main, [[113.0, 108.0, 200.0], [113.0, 132.0, 98.0], [215.0, 132.0, 98.0]]);
        let select = lay_out("view_select", &vars, view_size, &["play-selected-world", "create-new-world", "back"]).unwrap();
        assert_eq!(select[0], [59.0, 188.0, 150.0]);
        assert_eq!(select[1], [217.0, 188.0, 150.0]);
        assert_eq!(select[2][1], 212.0);
        let pause = lay_out("view_pause", &vars, view_size, &["return", "quit"]).unwrap();
        assert_eq!(pause, [[111.0, 108.0, 204.0], [111.0, 132.0, 204.0]]);
        assert!(lay_out("view_pause", &vars, view_size, &["return", "a-mod-row"]).is_none());
        if let Ok(path) = std::env::var("SUNRAY_PREVIEW") {
            let file = std::fs::File::create(path).unwrap();
            let mut encoder = png::Encoder::new(file, size[0], size[1]);
            encoder.set_color(png::ColorType::Rgba);
            encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        }
    }
}
