//! Semantic color slots, named after opencode-native's token hierarchy.
//! Values are the validated gp dark palette.

use opentui::prelude::{Color, Span, Stylize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub text: TextTokens,
    pub background: BackgroundTokens,
    pub feedback: FeedbackTokens,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextTokens {
    pub base: Color,
    pub muted: Color,
    pub selection: Color,
    pub action: ActionTokens,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionTokens {
    pub primary: ActionPrimary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionPrimary {
    pub base: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackgroundTokens {
    pub base: Color,
    pub selection: Color,
    pub feedback: FeedbackBackground,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeedbackBackground {
    pub error: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeedbackTokens {
    pub success: Color,
    pub warning: Color,
    pub error: Color,
}

impl Tokens {
    pub const DARK: Self = Self {
        text: TextTokens {
            base: Color::rgb(0xE6, 0xE9, 0xEF),
            muted: Color::rgb(0x9A, 0xA3, 0xB2),
            selection: Color::rgb(0xF5, 0xF8, 0xFF),
            action: ActionTokens {
                primary: ActionPrimary {
                    base: Color::rgb(0x67, 0xC8, 0xE8),
                },
            },
        },
        background: BackgroundTokens {
            base: Color::rgb(0x18, 0x1B, 0x21),
            selection: Color::rgb(0x2B, 0x4C, 0x7E),
            feedback: FeedbackBackground {
                error: Color::rgb(0x3A, 0x1E, 0x22),
            },
        },
        feedback: FeedbackTokens {
            success: Color::rgb(0x7B, 0xD8, 0x8F),
            warning: Color::rgb(0xF0, 0xB4, 0x54),
            error: Color::rgb(0xFF, 0xB0, 0xA8),
        },
    };

    /// Selection foreground overrides every semantic foreground.
    pub fn fg_for(&self, fg: Color, selected: bool) -> Color {
        if selected { self.text.selection } else { fg }
    }

    pub fn selection_bg(&self, selected: bool) -> Option<Color> {
        selected.then_some(self.background.selection)
    }
}

pub fn span(text: impl Into<String>, fg: Color, bg: Option<Color>) -> Span<'static> {
    let span = Span::raw(text.into()).fg(fg);
    match bg {
        Some(bg) => span.bg(bg),
        None => span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color) -> f64 {
        let channel = |value: u8| {
            let value = f64::from(value) / 255.0;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
    }

    fn contrast(a: Color, b: Color) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn dark_tokens_match_gp_palette_and_keep_readable_contrast() {
        let tokens = Tokens::DARK;
        assert_eq!(tokens.text.action.primary.base, Color::hex(0x67C8E8));
        assert_eq!(tokens.background.selection, Color::hex(0x2B4C7E));
        assert_eq!(tokens.background.feedback.error, Color::hex(0x3A1E22));
        assert_eq!(tokens.feedback.success, Color::hex(0x7BD88F));
        assert_eq!(tokens.feedback.warning, Color::hex(0xF0B454));
        assert_eq!(tokens.feedback.error, Color::hex(0xFFB0A8));

        let pairs = [
            (tokens.text.base, tokens.background.base),
            (tokens.text.muted, tokens.background.base),
            (tokens.text.selection, tokens.background.selection),
            (tokens.text.action.primary.base, tokens.background.base),
            (tokens.feedback.success, tokens.background.base),
            (tokens.feedback.warning, tokens.background.base),
            (tokens.feedback.error, tokens.background.base),
            (tokens.feedback.error, tokens.background.feedback.error),
        ];
        for (fg, bg) in pairs {
            assert!(
                contrast(fg, bg) >= 4.5,
                "expected readable contrast for {fg:?} on {bg:?}"
            );
        }
    }

    #[test]
    fn selection_foreground_overrides_semantic_colors() {
        let tokens = Tokens::DARK;
        assert_eq!(
            tokens.fg_for(tokens.feedback.error, true),
            tokens.text.selection
        );
        assert_eq!(
            tokens.fg_for(tokens.feedback.error, false),
            tokens.feedback.error
        );
        assert_eq!(tokens.selection_bg(true), Some(tokens.background.selection));
        assert_eq!(tokens.selection_bg(false), None);
    }
}
