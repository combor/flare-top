//! The glyph set. Panels draw in Unicode: braille plots, eighth-block bars,
//! rounded corners and state glyphs. Terminals that cannot show that get the
//! same frame rewritten cell by cell after drawing:
//!
//! - **Console** (the Linux console, `TERM=linux`): its font has blocks and
//!   square box lines but no braille, so plots become half blocks (`▀▄█`),
//!   corners square, and the symbols it lacks plain letters.
//! - **Ascii** (`--ascii`, or a locale that is not UTF-8): seven-bit only;
//!   plots become `'`, `.` and `:`, borders `+-|`, bars `#` on `.`.
//!
//! Rewriting the finished frame keeps every panel unaware of the charset.

use ratatui::buffer::Buffer;

/// What the terminal can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    /// Full Unicode, braille included.
    Unicode,
    /// The Linux console: blocks and square box lines, no braille.
    Console,
    /// Seven-bit ASCII.
    Ascii,
}

/// The glyphs panels draw with (always Unicode; see `translate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyphs {
    /// What the terminal can show; the frame is rewritten for it.
    pub charset: Charset,
    /// Healthy or running.
    pub ok: &'static str,
    /// Connecting or sleeping.
    pub waiting: &'static str,
    /// Failed.
    pub fail: &'static str,
    /// A notice.
    pub notice: &'static str,
    /// The empty part of a bar where no track colour is painted.
    pub track: &'static str,
}

impl Glyphs {
    /// The Unicode set, recording `charset` for the final rewrite and the diagnostics.
    pub const fn new(charset: Charset) -> Glyphs {
        Glyphs {
            charset,
            ok: "●",
            waiting: "◌",
            fail: "✕",
            notice: "▲",
            track: "░",
        }
    }
}

/// The charset to use and why: `--ascii`, then a locale that is not UTF-8
/// (ASCII), then `TERM=linux` (the console), else Unicode.
pub fn detect_charset(
    ascii: bool,
    env: &dyn Fn(&str) -> Option<String>,
) -> (Charset, &'static str) {
    if ascii {
        return (Charset::Ascii, "--ascii");
    }
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .find_map(|key| env(key).filter(|v| !v.is_empty()));
    if let Some(value) = locale
        && !value.to_ascii_lowercase().replace('-', "").contains("utf8")
    {
        return (Charset::Ascii, "the locale is not UTF-8");
    }
    if env("TERM").as_deref() == Some("linux") {
        return (
            Charset::Console,
            "TERM=linux: the Linux console has no braille, so plots are blocks",
        );
    }
    (Charset::Unicode, "UTF-8")
}

/// Rewrites every cell of `buf` for `charset`; Unicode leaves it as drawn.
pub fn translate(buf: &mut Buffer, charset: Charset) {
    if charset == Charset::Unicode {
        return;
    }
    for cell in &mut buf.content {
        let mut chars = cell.symbol().chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            if charset == Charset::Ascii && !cell.symbol().is_ascii() {
                cell.set_symbol("?");
            }
            continue;
        };
        if let Some(replacement) = glyph(c, charset) {
            cell.set_symbol(replacement);
        }
    }
}

/// `text` with each character rewritten for `charset` (the `--once` report).
pub fn translate_text(text: &str, charset: Charset) -> String {
    if charset == Charset::Unicode {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match glyph(c, charset) {
            Some(replacement) => out.push_str(replacement),
            None => out.push(c),
        }
    }
    out
}

/// Braille dots in the top half of a cell (rows 1 and 2) and the bottom half.
const BRAILLE_TOP: u32 = 0x01 | 0x02 | 0x08 | 0x10;
const BRAILLE_BOTTOM: u32 = 0x04 | 0x20 | 0x40 | 0x80;

/// The replacement for `c` in `charset`, or `None` to keep it.
fn glyph(c: char, charset: Charset) -> Option<&'static str> {
    let ascii = charset == Charset::Ascii;
    let pick =
        |console: &'static str, plain: &'static str| Some(if ascii { plain } else { console });
    if ('\u{2800}'..='\u{28FF}').contains(&c) {
        let dots = u32::from(c) - 0x2800;
        let (top, bottom) = (dots & BRAILLE_TOP != 0, dots & BRAILLE_BOTTOM != 0);
        return match (top, bottom) {
            (true, true) => pick("█", ":"),
            (true, false) => pick("▀", "'"),
            (false, true) => pick("▄", "."),
            (false, false) => Some(" "),
        };
    }
    match c {
        '╭' => pick("┌", "+"),
        '╮' => pick("┐", "+"),
        '╰' => pick("└", "+"),
        '╯' => pick("┘", "+"),
        '─' => pick("─", "-"),
        '│' => pick("│", "|"),
        '█' | '▉' | '▊' | '▋' => pick("█", "#"),
        '▌' | '▍' | '▎' | '▏' => pick("▌", "#"),
        '░' => pick("░", "."),
        '▒' => pick("▒", "="),
        '●' => pick("•", "*"),
        '◌' => pick("○", "o"),
        '✕' => Some("x"),
        '▲' => pick("▲", "^"),
        '▸' => pick("►", ">"),
        '←' => pick("←", "<"),
        '→' => pick("→", ">"),
        '↑' => pick("↑", "^"),
        '↓' => pick("↓", "v"),
        '↻' => Some("*"),
        '·' => pick("·", "."),
        '—' | '−' => Some("-"),
        '…' => Some("."),
        '°' => pick("°", " "),
        '≈' => pick("≈", "~"),
        c if ascii && !c.is_ascii() => Some("?"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;

    #[test]
    fn charset_detection() {
        let env = |vars: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                vars.iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        let detect = |ascii, vars| detect_charset(ascii, &env(vars)).0;
        assert_eq!(detect(false, &[("TERM", "linux")]), Charset::Console);
        assert_eq!(
            detect(false, &[("TERM", "linux"), ("LANG", "C")]),
            Charset::Ascii,
            "a console without UTF-8 gets ASCII"
        );
        assert_eq!(detect(false, &[("LANG", "en_US.UTF-8")]), Charset::Unicode);
        assert_eq!(
            detect(false, &[("LC_ALL", "C"), ("LANG", "en_US.UTF-8")]),
            Charset::Ascii
        );
        assert_eq!(
            detect(false, &[("LC_CTYPE", "pl_PL.utf8")]),
            Charset::Unicode
        );
        assert_eq!(detect(false, &[]), Charset::Unicode);
        assert_eq!(detect(true, &[("LANG", "en_US.UTF-8")]), Charset::Ascii);
    }

    fn frame(text: &str, charset: Charset) -> String {
        let width = u16::try_from(ratatui::text::Line::raw(text).width()).expect("short");
        let mut buf = Buffer::empty(Rect::new(0, 0, width, 1));
        buf.set_string(0, 0, text, ratatui::style::Style::default());
        translate(&mut buf, charset);
        (0..width)
            .map(|x| buf[(x, 0)].symbol().to_owned())
            .collect()
    }

    #[test]
    fn braille_becomes_blocks_or_marks() {
        // Top dots only, bottom dots only, both, none.
        let plot = "\u{2809}\u{28C0}\u{28FF}\u{2800}";
        assert_eq!(frame(plot, Charset::Console), "▀▄█ ");
        assert_eq!(frame(plot, Charset::Ascii), "'.: ");
        assert_eq!(frame(plot, Charset::Unicode), plot);
    }

    #[test]
    fn chrome_and_symbols_have_plain_forms() {
        let line = "╭ ● RUNNING ─ ▲ therm ✕ 71°C ≈3 —╮";
        assert_eq!(
            frame(line, Charset::Console),
            "┌ • RUNNING ─ ▲ therm x 71°C ≈3 -┐"
        );
        assert_eq!(
            frame(line, Charset::Ascii),
            "+ * RUNNING - ^ therm x 71 C ~3 -+"
        );
        assert_eq!(frame("████▌░░ ▒", Charset::Ascii), "#####.. =");
        assert_eq!(frame("名", Charset::Ascii).trim(), "?");
        assert_eq!(
            translate_text("≈113 GB/s · ▸ flare", Charset::Ascii),
            "~113 GB/s . > flare"
        );
    }

    #[test]
    fn every_glyph_flare_top_draws_is_ascii_in_ascii() {
        let drawn = "╭╮╰╯─│█▉▊▋▌▍▎▏░▒●◌✕▲▸←→↑↓↻·—−…°≈";
        assert!(translate_text(drawn, Charset::Ascii).is_ascii());
    }
}
