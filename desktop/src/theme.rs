use nsh_base::theme;
use nsh_core::prelude::*;
use snout::types::DesktopTheme;
use std::sync::LazyLock;

static APP_THEME: LazyLock<nsh_base::Theme> = LazyLock::new(|| {
    nsh_base::Theme::from_json(include_str!("theme.json"))
        .expect("the bundled desktop theme is valid")
});

pub fn apply(mode: DesktopTheme) {
    match mode {
        DesktopTheme::System => {
            set_color_scheme(nsh_core::platform::Appearance::System);
            nsh_core::element::set_tokens(APP_THEME.clone().into_tokens());
        }
        DesktopTheme::TokyoNight => nsh_omarchy::Theme::tokyo_night().apply(),
        DesktopTheme::FlexokiLight => nsh_omarchy::Theme::flexoki_light().apply(),
        DesktopTheme::Omarchy => {
            nsh_omarchy::follow_system();
            cleanup(nsh_omarchy::stop_following);
        }
    }
}

pub fn radius(max: f32) -> impl Fn() -> Points {
    move || px(theme().radius.0.min(max))
}

pub fn canvas() -> AdaptiveColor {
    theme().background
}
pub fn surface() -> AdaptiveColor {
    theme().card
}
pub fn ink() -> AdaptiveColor {
    theme().foreground
}

// Terminal palettes may assume a darker background than a workbench panel.
fn caption_color(muted: Hsla, ink: Hsla, panel: Hsla) -> Hsla {
    [muted, muted.mix(ink, 0.65), ink]
        .into_iter()
        .find(|color| color.contrast_ratio(panel) >= 4.5)
        .unwrap_or_else(|| panel.readable_text())
}

pub fn muted() -> AdaptiveColor {
    let t = theme();
    let secondary = t.muted_foreground;
    AdaptiveColor::new(
        caption_color(secondary.light, t.foreground.light, t.card.light),
        caption_color(secondary.dark, t.foreground.dark, t.card.dark),
    )
}
pub fn line() -> AdaptiveColor {
    theme().border
}
pub fn accent() -> AdaptiveColor {
    theme().primary
}
pub fn on_accent() -> AdaptiveColor {
    theme().primary_foreground
}
pub fn selection() -> AdaptiveColor {
    theme().accent
}
pub fn sidebar_surface() -> AdaptiveColor {
    theme().sidebar
}
pub fn danger() -> AdaptiveColor {
    theme().destructive
}

pub fn success() -> AdaptiveColor {
    theme()
        .color("success")
        .or_else(|| APP_THEME.color("success"))
        .expect("the desktop theme defines success")
}

pub fn warning() -> AdaptiveColor {
    theme()
        .color("warning")
        .or_else(|| APP_THEME.color("warning"))
        .expect("the desktop theme defines warning")
}

pub fn overlay() -> AdaptiveColor {
    theme()
        .color("overlay")
        .or_else(|| APP_THEME.color("overlay"))
        .expect("the desktop theme defines overlay")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omarchy_captions_keep_the_palette_and_read_clearly_on_cards() {
        for palette in [
            nsh_omarchy::Theme::tokyo_night(),
            nsh_omarchy::Theme::flexoki_light(),
        ] {
            let caption =
                caption_color(palette.secondary(), palette.foreground(), palette.surface());
            assert!(caption.contrast_ratio(palette.surface()) >= 4.5);
            assert!(caption.contrast_ratio(palette.background()) >= 4.5);
            assert_ne!(caption, palette.foreground());
        }
    }
}
