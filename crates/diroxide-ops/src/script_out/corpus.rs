//! Spike S6's corpus of odd names, held in memory only. No name here is
//! ever written to disk as a file or folder name: the tests check the
//! quoting as text, and the one real-shell group writes only its own
//! script file, under a plain name.
//!
//! The spike's 72nd case, bytes that are not UTF-8, cannot be a place's
//! text (a place holds a `String`), so it is not here.

/// What the spike found for a name, and so what the writer must do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Expect {
    /// Carried by every shell, and written.
    Written,
    /// Carried by POSIX shells only: Windows cannot hold the name, so
    /// the PowerShell form refuses it.
    NotOnWindows,
    /// Refused by every form: a hidden character, or empty or a dot.
    Refused,
}

/// One case: a plain label, the name, and what is expected.
pub(crate) struct Case {
    pub(crate) label: &'static str,
    pub(crate) name: String,
    pub(crate) expect: Expect,
}

fn case(label: &'static str, name: &str, expect: Expect) -> Case {
    Case {
        label,
        name: name.to_owned(),
        expect,
    }
}

/// The corpus, the spike's order.
pub(crate) fn corpus() -> Vec<Case> {
    use Expect::{NotOnWindows as W, Refused as R, Written as Y};
    let mut cases = vec![
        case("plain", "report.txt", Y),
        case("space inside", "two words.txt", Y),
        case("leading space", " lead", Y),
        case("trailing space", "trail ", W),
        case("trailing dot", "trail.", W),
        case("single quote", "it's", Y),
        case("only a single quote", "'", Y),
        case("double quote", "say \"hi\"", W),
        case("dollar variable", "$HOME", Y),
        case("dollar command", "$(id)", Y),
        case("dollar brace", "${x}", Y),
        case("backtick", "a`b", Y),
        case("backtick dollar", "`$x", Y),
        case("backslash", "a\\b", W),
        case("trailing backslash", "end\\", W),
        case("backslash then quote", "a\\\"b", W),
        case("ampersand", "a&b", Y),
        case("semicolon", "a;b", Y),
        case("pipe", "a|b", W),
        case("angle brackets", "a<b>c", W),
        case("hash first", "#tag", Y),
        case("hash inside", "a#b", Y),
        case("tilde alone", "~", Y),
        case("tilde user", "~root", Y),
        case("parentheses", "(1)", Y),
        case("brackets", "[a]", Y),
        case("braces with comma", "{a,b}", Y),
        case("star", "*", W),
        case("question mark", "?", W),
        case("leading dash", "-rf", Y),
        case("double dash", "--help", Y),
        case("percent pair", "%PATH%", Y),
        case("caret", "a^b", Y),
        case("exclamation", "!x", Y),
        case("two exclamations", "!!", Y),
        case("at sign first", "@args", Y),
        case("comma", "a,b", Y),
        case("equals", "a=b", Y),
        case("dot", ".", R),
        case("dot dot", "..", R),
        case("newline", "a\nb", R),
        case("carriage return", "a\rb", R),
        case("crlf", "a\r\nb", R),
        case("tab", "a\tb", R),
        case("control 01", "a\u{1}b", R),
        case("control 08 backspace", "a\u{8}b", R),
        case("control 1b escape", "a\u{1b}[31mb", R),
        case("control 7f delete", "a\u{7f}b", R),
        case("nul", "a\u{0}b", R),
        case("next line U+0085", "a\u{85}b", R),
        case("line separator U+2028", "a\u{2028}b", R),
        case("accented", "caf\u{e9}", Y),
        case("german", "Gr\u{f6}\u{df}e", Y),
        case("japanese", "\u{65e5}\u{672c}\u{8a9e}", Y),
        case("emoji zwj", "\u{1f426}\u{200d}\u{2b1b} crow", R),
        case("right-to-left mark", "\u{200f}abc", R),
        case("right-to-left override", "\u{202e}txt.exe", R),
        case("zero-width space", "a\u{200b}b", R),
        case("byte order mark", "\u{feff}abc", R),
        case("private use F03A", "C\u{f03a}", R),
        case("left single smart quote", "\u{2018}x", Y),
        case("right single smart quote", "x\u{2019}s", Y),
        case("low single smart quote", "\u{201a}x", Y),
        case("reversed single smart quote", "\u{201b}x", Y),
        case("smart double quotes", "\u{201c}y\u{201d}", Y),
        case("en dash first", "\u{2013}Path", Y),
        case("smart quote then dollar", "\u{2019}$(id)\u{2019}", Y),
        case("quote dollar paren", "'$(id)'", Y),
        case("empty", "", R),
    ];
    let mut long_ascii = "a".repeat(251);
    long_ascii.push_str(".txt");
    cases.push(Case {
        label: "255 bytes ascii",
        name: long_ascii,
        expect: Y,
    });
    let mut long_accented = "\u{e9}".repeat(127);
    long_accented.push('a');
    cases.push(Case {
        label: "255 bytes accented",
        name: long_accented,
        expect: Y,
    });
    cases
}
