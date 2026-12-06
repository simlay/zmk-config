use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::JsCast;
use web_sys::{window, Element, KeyboardEvent};

/// Default highlight color for `tap` legends (the base color of a key).
const DEFAULT_HIGHLIGHT: &str = "#ff4444";

/// Corner legend classes on merged keys. Each corner maps to exactly one
/// source layer of the merged `konomu` diagram (and `tr` doubles as the
/// `symbols` legends on the base layer). The corner colors live in the
/// SVG's <style> block, so when the index is built we read the actual
/// fill from the rendered legend element and derive a lighter highlight
/// shade from it — if the palette changes in the SVG, the highlights
/// follow automatically.
const CORNER_CLASSES: [&str; 4] = ["tl", "tr", "bl", "br"];

/// How much to mix a corner color toward white when deriving the
/// highlight shade for that corner's keys.
const HIGHLIGHT_MIX_TOWARD_WHITE: f64 = 0.45;

thread_local! {
    /// label -> list of (rect, highlight fill) for every key showing that
    /// label. Built once (lazily) on the first keypress so no DOM scanning
    /// or `getComputedStyle` happens while typing.
    static KEY_INDEX: RefCell<Option<HashMap<String, Vec<(Element, String)>>>> = const { RefCell::new(None) };
    /// Rects currently carrying an inline highlight fill, so keyup only
    /// touches those instead of every rect in the SVG.
    static ACTIVE_HIGHLIGHTS: RefCell<Vec<Element>> = const { RefCell::new(Vec::new()) };
}

/// Map key used in KEY_INDEX for glyph legends (they have no text).
fn glyph_index_key(id: &str) -> String {
    format!("glyph:{id}")
}

/// Parse a CSS color value ("rgb(r, g, b)" or "#rrggbb") into (r, g, b).
fn parse_color(value: &str) -> Option<(u8, u8, u8)> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some((r, g, b));
        }
        return None;
    }
    if let Some(rest) = value.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        // Separators may be commas, slashes, and/or whitespace in any mix,
        // e.g. "rgb(1, 2, 3)", "rgb(1 2 3)" or "rgb(1/2/3)". Collapse them
        // to spaces first so no empty tokens are produced.
        let normalized = rest.replace([',', '/'], " ");
        let mut parts = normalized.split_whitespace();
        let r = parts.next()?.trim().parse::<f64>().ok()? as u8;
        let g = parts.next()?.trim().parse::<f64>().ok()? as u8;
        let b = parts.next()?.trim().parse::<f64>().ok()? as u8;
        return Some((r, g, b));
    }
    None
}

/// Mix a color toward white by `mix` (0 = unchanged, 1 = white).
fn mix_toward_white((r, g, b): (u8, u8, u8), mix: f64) -> (u8, u8, u8) {
    let mix_ch = |c: u8| (c as f64 + (255.0 - c as f64) * mix).round().min(255.0) as u8;
    (mix_ch(r), mix_ch(g), mix_ch(b))
}

/// Highlight shade for a legend: `tap` legends get the default color,
/// corner legends get a shade of the color the legend actually has in the
/// SVG, read once at index-build time.
fn highlight_color_for(legend: &Element, is_tap: bool) -> String {
    if is_tap {
        return DEFAULT_HIGHLIGHT.to_string();
    }
    let win = match window() {
        Some(w) => w,
        None => return DEFAULT_HIGHLIGHT.to_string(),
    };
    let rgb = win
        .get_computed_style(legend)
        .ok()
        .flatten()
        .and_then(|cs| cs.get_property_value("fill").ok())
        .and_then(|fill| parse_color(&fill));
    match rgb {
        Some(rgb) => {
            let (r, g, b) = mix_toward_white(rgb, HIGHLIGHT_MIX_TOWARD_WHITE);
            format!("rgb({}, {}, {})", r, g, b)
        }
        None => DEFAULT_HIGHLIGHT.to_string(),
    }
}

/// Build the label -> highlight lookup table by walking the SVG once.
fn build_key_index() -> HashMap<String, Vec<(Element, String)>> {
    let mut index: HashMap<String, Vec<(Element, String)>> = HashMap::new();

    let document = match window().and_then(|win| win.document()) {
        Some(d) => d,
        None => return index,
    };
    // Only the key groups; rects and legends also carry the `key` token.
    let keys = match document.query_selector_all("g.key") {
        Ok(keys) => keys,
        Err(_) => return index,
    };

    for i in 0..keys.length() {
        let key_el: Element = match keys.get(i) {
            Some(node) => node.unchecked_into(),
            None => continue,
        };
        let rect = match key_el.query_selector("rect.key") {
            Ok(Some(rect)) => rect,
            _ => continue,
        };

        let legends = match key_el.query_selector_all("text, use") {
            Ok(legends) => legends,
            Err(_) => continue,
        };
        for j in 0..legends.length() {
            let legend: Element = match legends.get(j) {
                Some(node) => node.unchecked_into(),
                None => continue,
            };

            // Which legend class (if any) does this element carry?
            let classes = legend.class_list();
            let is_tap = if classes.contains("tap") {
                true
            } else if CORNER_CLASSES.iter().any(|c| classes.contains(c)) {
                false
            } else {
                continue;
            };

            let index_key = if legend.tag_name() == "text" {
                match legend.text_content() {
                    Some(content) => content.trim().to_uppercase(),
                    None => continue,
                }
            } else {
                // `use` element: index by its mdi glyph id.
                let mut glyph_id = None;
                for k in 0..classes.length() {
                    if let Some(token) = classes.item(k) {
                        if token.starts_with("mdi:") {
                            glyph_id = Some(token);
                            break;
                        }
                    }
                }
                match glyph_id {
                    Some(id) => glyph_index_key(&id),
                    None => continue,
                }
            };

            let color = highlight_color_for(&legend, is_tap);
            index.entry(index_key).or_default().push((rect.clone(), color));
        }
    }

    index
}

/// Which index keys a pressed keyboard key matches: uppercased legend text
/// and/or glyph ids.
fn get_index_keys(key: &str, e: &KeyboardEvent) -> Vec<String> {
    let code = e.code();
    let mut texts: Vec<String> = Vec::new();
    let mut glyphs: Vec<String> = Vec::new();
    match key {
        " " => glyphs.push("mdi:keyboard-space".into()),
        "Backspace" => {
            texts.push("BSPC".into());
            glyphs.push("mdi:backspace".into());
        }
        "Tab" => texts.push("↹".into()),
        "Enter" => texts.push("RET".into()),
        "Escape" => {
            texts.push("ESC".into());
            glyphs.push("mdi:keyboard-esc".into());
        }
        "ArrowLeft" => {
            texts.push("LEFT".into());
            glyphs.push("mdi:arrow-left-bold".into());
        }
        "ArrowUp" => {
            texts.push("UP".into());
            glyphs.push("mdi:arrow-up-bold".into());
        }
        "ArrowDown" => {
            texts.push("DOWN".into());
            glyphs.push("mdi:arrow-down-bold".into());
        }
        "ArrowRight" => {
            texts.push("RIGHT".into());
            glyphs.push("mdi:arrow-right-bold".into());
        }
        "Control" => {
            texts.push(if code.contains("Left") { "LCTRL" } else { "RCTRL" }.into());
            glyphs.push("mdi:apple-keyboard-control".into());
        }
        "Shift" => {
            texts.push(if code.contains("Left") { "LSHFT" } else { "RSHFT" }.into());
            glyphs.push("mdi:apple-keyboard-shift".into());
        }
        "Meta" => {
            texts.push(if code.contains("Left") { "LGUI" } else { "RGUI" }.into());
            glyphs.push("mdi:apple-keyboard-command".into());
        }
        _ if key.chars().count() == 1 => texts.push(key.to_uppercase()),
        _ => return Vec::new(),
    }
    texts.into_iter().map(|t| t.to_uppercase()).chain(glyphs.into_iter().map(|g| glyph_index_key(&g))).collect()
}

fn set_key_fill(rect: &Element, fill: &str) {
    use wasm_bindgen::JsValue;
    if let Ok(style) = js_sys::Reflect::get(rect, &JsValue::from_str("style")) {
        let _ = js_sys::Reflect::set(&style, &JsValue::from_str("fill"), &JsValue::from_str(fill));
    }
}

fn clear_active_highlights() {
    ACTIVE_HIGHLIGHTS.with(|active| {
        let mut active = active.borrow_mut();
        for rect in active.iter() {
            use wasm_bindgen::JsValue;
            // Setting the inline fill to "" removes it (SVG's own styling
            // shows through); only touches rects that were highlighted.
            if let Ok(style) = js_sys::Reflect::get(rect, &JsValue::from_str("style")) {
                let _ = js_sys::Reflect::set(&style, &JsValue::from_str("fill"), &JsValue::from_str(""));
            }
        }
        active.clear();
    });
}

/// Highlight every key on every layer whose legend matches the pressed
/// key. `tap` legends get the default red-ish highlight; corner legends
/// (`tl`/`tr`/`bl`/`br`, used by the merged `konomu` layer and the
/// `symbols` legends on the base layer) get a lighter shade of the color
/// that corner has in the SVG.
///
/// All DOM scanning happens once (lazily, on the first call); subsequent
/// calls are a hash lookup plus a few style writes.
pub fn highlight_pressed_keys(e: &KeyboardEvent) {
    let index_keys = get_index_keys(&e.key(), e);
    if index_keys.is_empty() {
        return;
    }

    KEY_INDEX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let index = guard.get_or_insert_with(build_key_index);

        // Clear any previous highlight first (covers key repeat) so that
        // ACTIVE_HIGHLIGHTS only ever holds the currently-lit rects.
        clear_active_highlights();

        ACTIVE_HIGHLIGHTS.with(|active| {
            let mut active = active.borrow_mut();
            for index_key in &index_keys {
                if let Some(targets) = index.get(index_key) {
                    for (rect, color) in targets {
                        set_key_fill(rect, color);
                        active.push(rect.clone());
                    }
                }
            }
        });
    });
}

/// Clear all key highlights (removes the inline fill so the SVG's own
/// styling shows through again).
pub fn clear_key_highlights() {
    clear_active_highlights();
}

/// Pure-logic tests: runnable with plain `cargo test` on the host.
#[cfg(test)]
mod tests {
    use super::{mix_toward_white, parse_color};

    #[test]
    fn parses_hex_colors() {
        assert_eq!(parse_color("#ff0000"), Some((255, 0, 0)));
        assert_eq!(parse_color("  #1a2b3c "), Some((26, 43, 60)));
    }

    #[test]
    fn parses_rgb_colors() {
        assert_eq!(parse_color("rgb(1, 2, 3)"), Some((1, 2, 3)));
        assert_eq!(parse_color("rgb(255, 0, 128)"), Some((255, 0, 128)));
        assert_eq!(parse_color("rgb(255,0,128)"), Some((255, 0, 128)));
    }

    #[test]
    fn rejects_invalid_colors() {
        assert_eq!(parse_color("not a color"), None);
        assert_eq!(parse_color("#fff"), None);
        assert_eq!(parse_color("#gggggg"), None);
        assert_eq!(parse_color("rgb(1, 2)"), None);
    }

    #[test]
    fn mixes_toward_white() {
        assert_eq!(mix_toward_white((0, 0, 0), 0.0), (0, 0, 0));
        assert_eq!(mix_toward_white((0, 0, 0), 1.0), (255, 255, 255));
        assert_eq!(mix_toward_white((100, 100, 100), 0.5), (178, 178, 178));
    }
}

/// Browser tests for the DOM/highlight wiring: run with
/// `wasm-pack test --headless --chrome`.
#[cfg(all(test, target_arch = "wasm32"))]
mod dom_tests {
    use super::*;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::*;
    use web_sys::{KeyboardEvent, KeyboardEventInit};

    /// Minimal two-key SVG: a `tap` legend ("A") and a corner legend ("S")
    /// with a known color, so the derived highlight shade is predictable.
    ///
    /// The fixture goes into a fresh container appended to `<body>` — never
    /// replace body's content: the wasm-bindgen-test harness reports results
    /// through an element in body, and wiping it makes the runner time out.
    /// Any fixture from a previous test is removed first, since all tests
    /// share one document.
    fn setup_svg() -> web_sys::Document {
        // Fresh state: each key press lazily builds the index from the DOM.
        KEY_INDEX.with(|cell| *cell.borrow_mut() = None);
        clear_active_highlights();

        let document = window().unwrap().document().unwrap();
        if let Some(old) = document.get_element_by_id("svg-fixture") {
            old.remove();
        }
        let container = document.create_element("div").unwrap();
        container.set_id("svg-fixture");
        container.set_inner_html(
            r#"
            <style>text.tl { fill: #ff0000; }</style>
            <svg>
              <g class="key"><rect class="key"/><text class="tap">A</text></g>
              <g class="key"><rect class="key"/><text class="tl">S</text></g>
            </svg>
            "#,
        );
        document.body().unwrap().append_child(&container).unwrap();
        document
    }

    fn inline_fill(rect: &Element) -> String {
        let style = js_sys::Reflect::get(rect, &wasm_bindgen::JsValue::from_str("style"));
        js_sys::Reflect::get(&style.unwrap(), &wasm_bindgen::JsValue::from_str("fill"))
            .ok()
            .and_then(|value| value.as_string())
            .unwrap_or_default()
    }

    fn rects(document: &web_sys::Document) -> Vec<Element> {
        let container = document.get_element_by_id("svg-fixture").unwrap();
        let nodes = container.query_selector_all("rect.key").unwrap();
        (0..nodes.length())
            .filter_map(|i| nodes.get(i))
            .map(|n| n.dyn_into::<Element>().ok())
            .collect::<Option<Vec<Element>>>()
            .expect("rect.key nodes should be Elements")
    }

    fn key_event(key: &str, code: &str) -> KeyboardEvent {
        let init = KeyboardEventInit::new();
        init.set_key(key);
        init.set_code(code);
        KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap()
    }

    #[wasm_bindgen_test]
    fn highlights_keys_matching_tap_legend() {
        let document = setup_svg();
        highlight_pressed_keys(&key_event("a", "KeyA"));

        let rects = rects(&document);
        // Chrome serializes the inline `#ff4444` fill back as rgb().
        assert_eq!(
            inline_fill(&rects[0]),
            "rgb(255, 68, 68)",
            "tap legend match gets the default highlight"
        );
        assert_eq!(inline_fill(&rects[1]), "");
    }

    #[wasm_bindgen_test]
    fn corner_legend_highlight_derives_from_legend_color() {
        let document = setup_svg();
        highlight_pressed_keys(&key_event("s", "KeyS"));

        let rects = rects(&document);
        assert_eq!(inline_fill(&rects[0]), "");
        // #ff0000 mixed 45% toward white -> rgb(255, 115, 115)
        assert_eq!(
            inline_fill(&rects[1]),
            "rgb(255, 115, 115)"
        );

        clear_key_highlights();
        assert_eq!(
            inline_fill(&rects[1]),
            "",
            "clear should remove the inline fill"
        );
    }

    #[wasm_bindgen_test]
    fn clear_removes_all_highlights() {
        let document = setup_svg();
        highlight_pressed_keys(&key_event("a", "KeyA"));
        clear_key_highlights();

        let rects = rects(&document);
        for rect in rects.iter() {
            assert_eq!(inline_fill(rect), "");
        }
    }

    #[wasm_bindgen_test]
    fn modifier_keys_match_left_and_right_legends() {
        let document = setup_svg();
        // No LCTRL/RCTRL legends in the fixture, so nothing should be lit.
        highlight_pressed_keys(&key_event("Control", "ControlLeft"));
        let rects = rects(&document);
        for rect in rects.iter() {
            assert_eq!(inline_fill(rect), "");
        }
    }
}