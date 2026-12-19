//! The glyph set. Unicode throughout: braille plots, eighth-block bars, rounded
//! corners and state glyphs. Terminals without braille (the Linux console, a
//! non-UTF-8 locale) are detected so the diagnostics can say so.

/// What the terminal can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    /// Full Unicode, braille included.
    Unicode,
    /// The Linux console or a non-UTF-8 locale: braille and some glyphs will not show.
    Limited,
}

/// The glyphs panels draw with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyphs {
    /// What the terminal can show.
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
    /// The Unicode set, recording `charset` for the diagnostics.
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

/// Detects the charset from `TERM` and the locale variables.
pub fn detect_charset(env: &dyn Fn(&str) -> Option<String>) -> (Charset, &'static str) {
    if env("TERM").as_deref() == Some("linux") {
        return (
            Charset::Limited,
            "TERM=linux: the Linux console has no braille",
        );
    }
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .find_map(|key| env(key).filter(|v| !v.is_empty()));
    match locale {
        Some(value) if !value.to_ascii_lowercase().replace('-', "").contains("utf8") => {
            (Charset::Limited, "the locale is not UTF-8")
        }
        _ => (Charset::Unicode, "UTF-8"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charset_detection() {
        let env = |vars: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                vars.iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        assert_eq!(
            detect_charset(&env(&[("TERM", "linux")])).0,
            Charset::Limited
        );
        assert_eq!(
            detect_charset(&env(&[("LANG", "en_US.UTF-8")])).0,
            Charset::Unicode
        );
        assert_eq!(
            detect_charset(&env(&[("LC_ALL", "C"), ("LANG", "en_US.UTF-8")])).0,
            Charset::Limited
        );
        assert_eq!(
            detect_charset(&env(&[("LC_CTYPE", "pl_PL.utf8")])).0,
            Charset::Unicode
        );
        assert_eq!(detect_charset(&env(&[])).0, Charset::Unicode);
    }
}
