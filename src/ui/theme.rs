//! Colours: Flare's palette, resolved once per colour depth and look into
//! ready-made styles, so drawing does no colour maths and panels never name an
//! RGB value.

use ratatui::style::{Color, Modifier, Style};

/// How many colours the terminal shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    /// 24-bit RGB.
    TrueColor,
    /// The xterm 256-colour palette.
    Xterm256,
    /// The terminal theme's 16 ANSI colours.
    Ansi16,
    /// No colour: bold, dim and reverse only.
    Mono,
}

/// Whose background the screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The terminal's own background and foreground; only chips are painted.
    Terminal,
    /// Flare's navy canvas on every cell (TrueColor and 256 colours only).
    Flare,
}

/// State and chrome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The full-screen fill.
    Canvas,
    /// An overlay background (help).
    Raised,
    /// A selected table row.
    Selected,
    /// The empty part of a bar.
    Track,
    /// Borders, labels, units.
    Muted,
    /// Values and titles.
    Text,
    /// The title, the active tab, connecting.
    Accent,
    /// Healthy states.
    Ok,
    /// Warnings.
    Notice,
    /// Failures.
    Alert,
    /// Sleeping.
    Sleep,
}

/// Series identity: a plot line keeps its hue on every panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hue {
    /// PREFILL, DEPTH, POWER.
    Cyan,
    /// GENERATION, UTIL.
    Green,
    /// VERIFY, MEM.
    Purple,
    /// ACCEPTANCE, TEMP.
    Gold,
}

/// One colour at each depth. The 256 and 16-colour values are chosen, never
/// computed by downsampling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ink {
    /// TrueColor value.
    pub rgb: (u8, u8, u8),
    /// Xterm256 index.
    pub xterm: u8,
    /// Ansi16 colour; `None` means the terminal's default.
    pub ansi: Option<Color>,
}

/// Every colour flare-top uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Full-screen fill under the Flare look; ink on chips.
    pub canvas: Ink,
    /// Values and titles under the Flare look.
    pub text: Ink,
    /// Chrome.
    pub muted: Ink,
    /// Bar tracks under the Flare look.
    pub track: Ink,
    /// Accent and the cyan series.
    pub cyan: Ink,
    /// Ok and the green series.
    pub green: Ink,
    /// Sleep and the purple series.
    pub purple: Ink,
    /// Notice and the gold series.
    pub gold: Ink,
    /// Failures.
    pub alert: Ink,
    /// Overlay background under the Flare look.
    pub raised: Ink,
    /// Selected row under the Flare look.
    pub selected: Ink,
}

const fn ink(rgb: (u8, u8, u8), xterm: u8, ansi: Option<Color>) -> Ink {
    Ink { rgb, xterm, ansi }
}

/// Flare's dashboard colours plus an alert red.
pub const FLARE: Palette = Palette {
    canvas: ink((0x0D, 0x12, 0x1C), 233, None),
    text: ink((0xDD, 0xE8, 0xF2), 254, None),
    muted: ink((0x7E, 0x92, 0xA6), 246, None),
    track: ink((0x32, 0x40, 0x50), 237, None),
    cyan: ink((0x54, 0xD6, 0xDF), 80, Some(Color::Cyan)),
    green: ink((0x91, 0xDE, 0x8B), 114, Some(Color::Green)),
    purple: ink((0xBF, 0x9D, 0xF5), 183, Some(Color::Magenta)),
    gold: ink((0xF4, 0xC4, 0x70), 222, Some(Color::Yellow)),
    alert: ink((0xF0, 0x50, 0x6E), 204, Some(Color::Red)),
    raised: ink((0x16, 0x1F, 0x2E), 234, None),
    selected: ink((0x1A, 0x25, 0x36), 235, None),
};

const ROLES: usize = 11;
const HUES: usize = 4;

/// Styles for every role and hue at one depth and look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    depth: Depth,
    look: Look,
    roles: [Style; ROLES],
    hues: [Style; HUES],
    badges: [Style; ROLES],
}

impl Theme {
    /// Resolves `palette` for `depth` and `look`. `Look::Flare` below 256
    /// colours resolves as `Look::Terminal`.
    pub fn resolve(palette: &Palette, depth: Depth, look: Look) -> Theme {
        let look = match (look, depth) {
            (Look::Flare, Depth::TrueColor | Depth::Xterm256) => Look::Flare,
            _ => Look::Terminal,
        };
        let paint = look == Look::Flare;
        let color = |i: Ink| -> Option<Color> {
            match depth {
                Depth::TrueColor => Some(Color::Rgb(i.rgb.0, i.rgb.1, i.rgb.2)),
                Depth::Xterm256 => Some(Color::Indexed(i.xterm)),
                Depth::Ansi16 => i.ansi,
                Depth::Mono => None,
            }
        };
        let fg = |i: Ink| color(i).map_or_else(Style::new, |c| Style::new().fg(c));
        let bg = |i: Ink| color(i).map_or_else(Style::new, |c| Style::new().bg(c));
        let dim_below_256 = |s: Style| match depth {
            Depth::Ansi16 | Depth::Mono => s.add_modifier(Modifier::DIM),
            Depth::TrueColor | Depth::Xterm256 => s,
        };

        let muted = dim_below_256(fg(palette.muted));
        let hue_ink = |role: Role| match role {
            Role::Ok => Some(palette.green),
            Role::Notice => Some(palette.gold),
            Role::Alert => Some(palette.alert),
            Role::Sleep => Some(palette.purple),
            Role::Accent => Some(palette.cyan),
            _ => None,
        };
        let role_style = |role: Role| -> Style {
            match role {
                Role::Canvas if paint => bg(palette.canvas).patch(fg(palette.text)),
                Role::Text if paint => fg(palette.text),
                Role::Raised if paint => bg(palette.raised),
                Role::Selected if paint => bg(palette.selected),
                Role::Track if paint => bg(palette.track),
                Role::Canvas | Role::Text | Role::Raised => Style::new(),
                Role::Selected => Style::new().add_modifier(Modifier::REVERSED),
                Role::Track | Role::Muted => muted,
                Role::Alert if depth == Depth::Mono => {
                    Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD)
                }
                Role::Accent | Role::Ok | Role::Notice | Role::Alert | Role::Sleep => {
                    hue_ink(role).map_or_else(Style::new, fg)
                }
            }
        };
        let badge_style = |role: Role| -> Style {
            let Some(ink) = hue_ink(role) else {
                return role_style(role);
            };
            match depth {
                Depth::Mono => Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD),
                Depth::Ansi16 => bg(ink).fg(Color::Black).add_modifier(Modifier::BOLD),
                Depth::TrueColor | Depth::Xterm256 => bg(ink)
                    .patch(fg(palette.canvas))
                    .add_modifier(Modifier::BOLD),
            }
        };

        let all_roles = [
            Role::Canvas,
            Role::Raised,
            Role::Selected,
            Role::Track,
            Role::Muted,
            Role::Text,
            Role::Accent,
            Role::Ok,
            Role::Notice,
            Role::Alert,
            Role::Sleep,
        ];
        Theme {
            depth,
            look,
            roles: all_roles.map(&role_style),
            hues: [palette.cyan, palette.green, palette.purple, palette.gold].map(&fg),
            badges: all_roles.map(&badge_style),
        }
    }

    /// The style of a role.
    pub fn role(&self, role: Role) -> Style {
        self.roles[role as usize]
    }

    /// The style of a series.
    pub fn hue(&self, hue: Hue) -> Style {
        self.hues[hue as usize]
    }

    /// A chip or badge: dark ink on the role's colour (reverse video in Mono).
    /// Meaningful for `Accent`, `Ok`, `Notice`, `Alert` and `Sleep`.
    pub fn badge(&self, role: Role) -> Style {
        self.badges[role as usize]
    }

    /// The style to fill every cell with first, if this look paints a canvas.
    pub fn canvas(&self) -> Option<Style> {
        (self.look == Look::Flare).then(|| self.role(Role::Canvas))
    }

    /// Whether bar tracks are drawn as a `░` glyph rather than a background.
    pub fn track_is_glyph(&self) -> bool {
        self.look == Look::Terminal
    }

    /// The depth this theme was resolved for.
    pub fn depth(&self) -> Depth {
        self.depth
    }

    /// The look in effect (`Flare` below 256 colours becomes `Terminal`).
    pub fn look(&self) -> Look {
        self.look
    }
}

/// Picks the colour depth. `forced` is `--color` or `FLARE_TOP_COLOR`; `env`
/// reads the environment. Returns the depth and why, for the diagnostics.
pub fn detect_depth(
    forced: Option<Depth>,
    env: &dyn Fn(&str) -> Option<String>,
) -> (Depth, &'static str) {
    if let Some(depth) = forced {
        return (depth, "--color or FLARE_TOP_COLOR");
    }
    if env("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return (Depth::Mono, "NO_COLOR is set");
    }
    let colorterm = env("COLORTERM").unwrap_or_default().to_ascii_lowercase();
    if colorterm.contains("truecolor") || colorterm.contains("24bit") {
        return (Depth::TrueColor, "COLORTERM says truecolor");
    }
    let term = env("TERM").unwrap_or_default();
    if term.ends_with("-direct") {
        return (Depth::TrueColor, "TERM ends in -direct");
    }
    if term.contains("256color") {
        return (Depth::Xterm256, "TERM contains 256color");
    }
    (
        Depth::Ansi16,
        "neither COLORTERM nor TERM promises more than 16 colours",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    type Vars = &'static [(&'static str, &'static str)];

    fn env_of(vars: Vars) -> impl Fn(&str) -> Option<String> {
        move |key| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    #[test]
    fn depth_detection() {
        let cases: &[(Option<Depth>, Vars, Depth)] = &[
            (
                Some(Depth::Xterm256),
                &[("NO_COLOR", "1"), ("COLORTERM", "truecolor")],
                Depth::Xterm256,
            ),
            (
                None,
                &[("NO_COLOR", "1"), ("COLORTERM", "truecolor")],
                Depth::Mono,
            ),
            (
                None,
                &[("NO_COLOR", ""), ("COLORTERM", "truecolor")],
                Depth::TrueColor,
            ),
            (None, &[("COLORTERM", "24bit")], Depth::TrueColor),
            (None, &[("TERM", "xterm-direct")], Depth::TrueColor),
            (None, &[("TERM", "tmux-256color")], Depth::Xterm256),
            (None, &[("TERM", "xterm")], Depth::Ansi16),
            (None, &[("TERM", "linux")], Depth::Ansi16),
            (None, &[], Depth::Ansi16),
        ];
        for (forced, vars, expected) in cases {
            assert_eq!(
                detect_depth(*forced, &env_of(vars)).0,
                *expected,
                "{forced:?} {vars:?}"
            );
        }
    }

    #[test]
    fn terminal_look_paints_nothing_but_chips() {
        for depth in [Depth::TrueColor, Depth::Xterm256, Depth::Ansi16] {
            let theme = Theme::resolve(&FLARE, depth, Look::Terminal);
            assert_eq!(theme.canvas(), None);
            assert_eq!(theme.role(Role::Text), Style::new(), "{depth:?}");
            assert_eq!(theme.role(Role::Canvas), Style::new(), "{depth:?}");
            assert_eq!(theme.role(Role::Raised), Style::new(), "{depth:?}");
            assert_eq!(
                theme.role(Role::Selected),
                Style::new().add_modifier(Modifier::REVERSED)
            );
            assert!(theme.track_is_glyph());
            assert!(theme.badge(Role::Accent).bg.is_some(), "{depth:?}");
        }
    }

    #[test]
    fn flare_look_paints_the_canvas() {
        let theme = Theme::resolve(&FLARE, Depth::TrueColor, Look::Flare);
        let canvas = theme.canvas().unwrap_or_default();
        assert_eq!(canvas.bg, Some(Color::Rgb(0x0D, 0x12, 0x1C)));
        assert_eq!(canvas.fg, Some(Color::Rgb(0xDD, 0xE8, 0xF2)));
        assert_eq!(
            theme.role(Role::Selected).bg,
            Some(Color::Rgb(0x1A, 0x25, 0x36))
        );
        assert!(!theme.track_is_glyph());

        let theme = Theme::resolve(&FLARE, Depth::Xterm256, Look::Flare);
        assert_eq!(theme.role(Role::Track).bg, Some(Color::Indexed(237)));
    }

    #[test]
    fn flare_look_below_256_colours_is_the_terminal_look() {
        for depth in [Depth::Ansi16, Depth::Mono] {
            let theme = Theme::resolve(&FLARE, depth, Look::Flare);
            assert_eq!(theme.look(), Look::Terminal);
            assert_eq!(theme, Theme::resolve(&FLARE, depth, Look::Terminal));
        }
    }

    #[test]
    fn muted_is_dim_only_below_256_colours() {
        let true_color = Theme::resolve(&FLARE, Depth::TrueColor, Look::Terminal).role(Role::Muted);
        assert_eq!(true_color, Style::new().fg(Color::Rgb(0x7E, 0x92, 0xA6)));
        let ansi = Theme::resolve(&FLARE, Depth::Ansi16, Look::Terminal).role(Role::Muted);
        assert_eq!(ansi, Style::new().add_modifier(Modifier::DIM));
    }

    #[test]
    fn badges_use_dark_ink() {
        let badge = Theme::resolve(&FLARE, Depth::TrueColor, Look::Terminal).badge(Role::Accent);
        assert_eq!(badge.fg, Some(Color::Rgb(0x0D, 0x12, 0x1C)));
        assert_eq!(badge.bg, Some(Color::Rgb(0x54, 0xD6, 0xDF)));
        let badge = Theme::resolve(&FLARE, Depth::Ansi16, Look::Terminal).badge(Role::Notice);
        assert_eq!(
            (badge.fg, badge.bg),
            (Some(Color::Black), Some(Color::Yellow))
        );
    }

    #[test]
    fn mono_has_no_colour() {
        let theme = Theme::resolve(&FLARE, Depth::Mono, Look::Terminal);
        let roles = [
            Role::Canvas,
            Role::Raised,
            Role::Selected,
            Role::Track,
            Role::Muted,
            Role::Text,
            Role::Accent,
            Role::Ok,
            Role::Notice,
            Role::Alert,
            Role::Sleep,
        ];
        for role in roles {
            for style in [theme.role(role), theme.badge(role)] {
                assert_eq!((style.fg, style.bg), (None, None), "{role:?}");
            }
        }
        for hue in [Hue::Cyan, Hue::Green, Hue::Purple, Hue::Gold] {
            assert_eq!(theme.hue(hue), Style::new());
        }
        assert!(
            theme
                .badge(Role::Accent)
                .add_modifier
                .contains(Modifier::REVERSED)
        );
        assert!(
            theme
                .role(Role::Alert)
                .add_modifier
                .contains(Modifier::REVERSED)
        );
    }
}
