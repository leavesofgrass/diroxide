//! The highlighter must never hang (R17, spike H2): arbitrary bytes, as
//! text, through each language of the allow-list, under libFuzzer's
//! timeout (run with `-timeout=2`). The first byte picks the language.
//!
//! FZ6: the call is the product's budget on the product's code path
//! (`highlight_within`, the same budget the viewer's worker keeps: the
//! default caps, the deadline and the cancel checked before every line),
//! with one value changed, the grammar given no line over 16 bytes. Under
//! the sanitizer and coverage the highlighter runs about 75 times slower
//! than a release build, and one line's parse cannot be stopped: a
//! 64-byte Markdown line of code spans takes 48 ms in a release build and
//! 3 seconds here, since each span compiles a backreference pattern
//! afresh. At 16 bytes the worst line stays well under the second the
//! deadline leaves, so a timeout means growth (across lines, contexts and
//! nesting), not the sanitizer's constant factor. The product's ceiling,
//! 500 bytes, is covered by the preview crate's native tests. The syntax
//! set is loaded and the nine grammars warmed in libFuzzer's init,
//! outside every input's time, as the worker does before a file's
//! deadline starts.

#![no_main]

use diroxide_preview::highlight::{Caps, Language, highlight_within, load_syntax_set};
use libfuzzer_sys::fuzz_target;

/// The longest line the grammar is given here, in bytes.
const FUZZ_LINE_BYTES: u64 = 16;

fuzz_target!(
    init: {
        let _ = load_syntax_set();
    },
    |data: &[u8]| {
        let Some((&pick, rest)) = data.split_first() else {
            return;
        };
        let language = Language::ALL[usize::from(pick) % Language::ALL.len()];
        let text = String::from_utf8_lossy(rest);
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let caps = Caps {
            deadline: std::time::Duration::from_secs(1),
            ..Caps::default()
        };
        let _ = highlight_within(language, &lines, &caps, FUZZ_LINE_BYTES);
    }
);
