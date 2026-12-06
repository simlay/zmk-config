use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlElement};

use crate::words::{SimpleRng, WORDS};

const TYPING_WINDOW_MS: u64 = 3 * 60 * 1000;
const WORD_TIME_LIMIT_MS: u64 = 60 * 1000;
const TYPING_WORD_COUNT: usize = 100;

#[derive(Clone)]
pub struct TypingTest {
    current_text: String,
    position: usize,
    char_states: Vec<u8>, // 0=pending, 1=confirmed, 2=wrong
    start_time: Option<u64>,
    // Each completed word records its finish timestamp and how long it took
    // to type (from first letter to last letter), in milliseconds.
    word_times: Vec<(u64, u64)>,
    current_word_start: Option<u64>,
    is_finished: bool,
    custom_text: Option<String>,
    rng: SimpleRng,
}

impl TypingTest {
    pub fn new() -> Self {
        // Use current time in ms as seed for different text each time
        let seed = (js_sys::Date::now() / 1000.0) as u64;
        Self {
            current_text: String::new(),
            position: 0,
            char_states: Vec::new(),
            start_time: None,
            word_times: Vec::new(),
            current_word_start: None,
            is_finished: false,
            custom_text: None,
            rng: SimpleRng::new(seed),
        }
    }

    pub fn generate_random_text(&mut self) {
        let mut text = String::with_capacity(TYPING_WORD_COUNT * 5);
        for i in 0..TYPING_WORD_COUNT {
            if i > 0 {
                text.push(' ');
            }
            let word_idx = self.rng.next_usize(WORDS.len());
            text.push_str(WORDS[word_idx]);
        }
        self.current_text = text;
        self.custom_text = None;
    }

    pub fn init_char_states(&mut self) {
        self.char_states = vec![0u8; self.current_text.len()];
    }

    pub fn render_text(
        text_display: &Element,
        wpm_display: &HtmlElement,
        position: usize,
        char_states: &[u8],
        current_text: &str,
        word_times: &[(u64, u64)],
    ) {
        // Clear and rebuild the text display
        let _ = text_display.set_inner_html("");
        
        let document = web_sys::window().unwrap().document().unwrap();
        
        for (i, ch) in current_text.chars().enumerate() {
            let span: HtmlElement = document.create_element("span").unwrap().unchecked_into();
            span.set_class_name("char");
            span.set_text_content(Some(&ch.to_string()));

            let class_name = match char_states[i] {
                1 => "char correct",
                2 => "char wrong",
                _ if i == position => "char current",
                _ => "char pending",
            };
            span.set_class_name(class_name);

            let _ = text_display.append_child(&span);
        }

        // Scroll current character into view
        if let Ok(nodes) = document.query_selector_all(".current") {
            if nodes.length() > 0 {
                if let Some(current_span) = nodes.get(0) {
                    // Use js_sys to call scrollIntoView directly
                    use wasm_bindgen::JsValue;
                    let _ = js_sys::Reflect::get(&current_span, &JsValue::from_str("scrollIntoView"))
                        .and_then(|scroll_into_view| {
                            if let Some(func) = scroll_into_view.dyn_ref::<js_sys::Function>() {
                                func.call0(&JsValue::NULL).map(|_| ())
                            } else {
                                Err(scroll_into_view)
                            }
                        });
                }
            }
        }

        // Update WPM based on the time taken to type each word.
        let now = js_sys::Date::now() as u64;
        // Only consider words typed recently that were each completed within
        // the per-word time limit (a longer duration means the user walked away).
        let valid_words: Vec<&(u64, u64)> = word_times
            .iter()
            .filter(|&&(end, duration)| {
                now - end < TYPING_WINDOW_MS && duration <= WORD_TIME_LIMIT_MS
            })
            .collect();

        if valid_words.is_empty() {
            let _ = wpm_display.set_text_content(Some("WPM: 0"));
            return;
        }

        let total_duration_ms: u64 = valid_words.iter().map(|&&(_, duration)| duration).sum();
        let elapsed_min = total_duration_ms as f64 / 60000.0;
        if elapsed_min <= 0.0 {
            let _ = wpm_display.set_text_content(Some("WPM: 0"));
            return;
        }

        let wpm = (valid_words.len() as f64 / elapsed_min).round() as u32;
        let _ = wpm_display.set_text_content(Some(&format!("WPM: {}", wpm)));
    }

    pub fn advance_position(&mut self) {
        let now = js_sys::Date::now() as u64;
        let p = self.position;

        // A new word begins when typing the very first character of the text
        // or the character that immediately follows a space.
        let starts_word = p == 0 || self.current_text.chars().nth(p - 1) == Some(' ');
        if starts_word {
            self.current_word_start = Some(now);
        }

        // A word finishes when the typed character is followed by a space or
        // is the final character of the text (its last letter was just typed).
        let word_finished = p + 1 >= self.current_text.len()
            || self.current_text.chars().nth(p + 1) == Some(' ');
        if word_finished {
            if let Some(start) = self.current_word_start {
                self.word_times.push((now, now - start));
            }
            self.current_word_start = None;
        }

        self.position += 1;
        if self.position >= self.current_text.len() {
            self.is_finished = true;
        }
    }

    pub fn handle_key_press(&mut self, key: char, text_display: &Element, wpm_display: &HtmlElement) {
        if self.is_finished || self.position >= self.current_text.len() {
            return;
        }

        if self.start_time.is_none() {
            self.start_time = Some(js_sys::Date::now() as u64);
        }

        let expected = self.current_text.chars().nth(self.position).unwrap();

        if key == expected {
            self.char_states[self.position] = 1; // confirmed
        } else {
            self.char_states[self.position] = 2; // wrong
        }

        self.advance_position();
        Self::render_text(text_display, wpm_display, self.position, &self.char_states, &self.current_text, &self.word_times);
    }

    pub fn handle_backspace(&mut self, text_display: &Element, wpm_display: &HtmlElement) {
        if self.position == 0 {
            return;
        }

        self.position -= 1;

        if self.current_text.chars().nth(self.position) == Some(' ') && !self.word_times.is_empty() {
            self.word_times.pop();
        }

        self.char_states[self.position] = 0; // pending

        Self::render_text(text_display, wpm_display, self.position, &self.char_states, &self.current_text, &self.word_times);
    }

    pub fn start_new_text(&mut self, text_display: &Element, wpm_display: &HtmlElement) {
        if let Some(ref custom) = self.custom_text {
            self.current_text = custom.clone();
        } else {
            self.generate_random_text();
        }
        self.position = 0;
        self.start_time = None;
        self.word_times.clear();
        self.is_finished = false;
        self.init_char_states();
        Self::render_text(text_display, wpm_display, self.position, &self.char_states, &self.current_text, &self.word_times);
    }

    pub fn submit_custom_text(&mut self, text: &str, text_display: &Element, wpm_display: &HtmlElement) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        self.custom_text = Some(trimmed.to_string());
        self.start_new_text(text_display, wpm_display);
    }
}

/// Browser tests (need a real clock and DOM): run with
/// `wasm-pack test --headless --chrome`.
#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::*;

    fn elements() -> (Element, HtmlElement) {
        let document = web_sys::window().unwrap().document().unwrap();
        let text_display = document.create_element("div").unwrap();
        let wpm_display: HtmlElement = document
            .create_element("div")
            .unwrap()
            .dyn_into()
            .unwrap();
        (text_display, wpm_display)
    }

    #[wasm_bindgen_test]
    fn random_text_has_only_known_words() {
        let mut test = TypingTest::new();
        test.generate_random_text();

        let words: Vec<&str> = test.current_text.split(' ').collect();
        assert_eq!(words.len(), TYPING_WORD_COUNT);
        for word in words {
            assert!(WORDS.contains(&word), "unexpected word: {word}");
        }
    }

    #[wasm_bindgen_test]
    fn word_times_record_completed_words() {
        let (td, wp) = elements();
        let mut test = TypingTest::new();
        test.submit_custom_text("ab cd", &td, &wp);

        test.handle_key_press('a', &td, &wp);
        assert!(
            test.word_times.is_empty(),
            "a partially typed word should not be recorded"
        );

        test.handle_key_press('b', &td, &wp);
        assert_eq!(
            test.word_times.len(),
            1,
            "the word before the space should be recorded once finished"
        );
    }

    #[wasm_bindgen_test]
    fn wpm_ignores_stale_and_over_limit_words() {
        let (td, wp) = elements();
        let now = js_sys::Date::now() as u64;

        // One word typed over 30 s, finished 1 s ago -> 1 word / 0.5 min = 2 WPM.
        let word_times = [(now - 1_000, 30_000)];
        let text = "x";
        let char_states = vec![0u8; text.len()];
        TypingTest::render_text(&td, &wp, 0, &char_states, text, &word_times);
        assert_eq!(wp.text_content().as_deref(), Some("WPM: 2"));

        // A word that took longer than the per-word limit is ignored.
        let word_times = [(now, 61_000)];
        TypingTest::render_text(&td, &wp, 0, &char_states, text, &word_times);
        assert_eq!(wp.text_content().as_deref(), Some("WPM: 0"));

        // Words older than the typing window are ignored.
        let word_times = [(now - 200_000, 10_000)];
        TypingTest::render_text(&td, &wp, 0, &char_states, text, &word_times);
        assert_eq!(wp.text_content().as_deref(), Some("WPM: 0"));
    }

    #[wasm_bindgen_test]
    fn finish_detects_end_of_text() {
        let (td, wp) = elements();
        let mut test = TypingTest::new();
        test.submit_custom_text("ab", &td, &wp);

        test.handle_key_press('a', &td, &wp);
        assert!(!test.is_finished);

        test.handle_key_press('b', &td, &wp);
        assert!(test.is_finished, "typing the last character should finish the test");

        // Further input is ignored once finished.
        test.handle_key_press('c', &td, &wp);
        assert_eq!(test.position, 2);
    }
}
