//! Colours, fonts and small widget builders shared by every panel.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::Button;
pub use view::font;

pub const PANEL: Color = Color::srgba(0.09, 0.10, 0.12, 0.90);
/// Big panels over the world: opaque, because blending is linear and even 3%
/// of a white bubble shows plainly through a panel this dark.
pub const PANEL_SOLID: Color = Color::srgb(0.09, 0.10, 0.12);
pub const PANEL_EDGE: Color = Color::srgba(1.0, 1.0, 1.0, 0.10);
pub const INSET: Color = Color::srgba(1.0, 1.0, 1.0, 0.05);
pub const BUTTON: Color = Color::srgb(0.20, 0.21, 0.24);
pub const BUTTON_HOVER: Color = Color::srgb(0.29, 0.30, 0.34);
pub const BUTTON_DISABLED: Color = Color::srgb(0.14, 0.14, 0.16);
pub const ACTIVE: Color = Color::srgb(0.96, 0.72, 0.24);
pub const TEXT: Color = Color::srgb(0.96, 0.94, 0.89);
pub const MUTED: Color = Color::srgb(0.68, 0.66, 0.62);
pub const FAINT: Color = Color::srgb(0.45, 0.44, 0.42);
pub const TEXT_DARK: Color = Color::srgb(0.12, 0.10, 0.08);
pub const GOOD: Color = Color::srgb(0.45, 0.86, 0.52);
pub const BAD: Color = Color::srgb(1.0, 0.45, 0.38);
pub const WARN: Color = Color::srgb(1.0, 0.72, 0.30);
pub const BAR_BACK: Color = Color::srgba(1.0, 1.0, 1.0, 0.10);

/// Body text size, logical pixels.
pub const BODY: f32 = 17.0;
pub const SMALL: f32 = 14.5;
pub const TITLE: f32 = 22.0;

pub fn text(value: impl Into<String>, size: f32) -> impl Bundle {
    (
        Text::new(value),
        font(size, 500),
        TextColor(TEXT),
        Pickable::IGNORE,
    )
}

pub fn text_colored(value: impl Into<String>, size: f32, weight: u16, color: Color) -> impl Bundle {
    (
        Text::new(value),
        font(size, weight),
        TextColor(color),
        Pickable::IGNORE,
    )
}

pub fn panel() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(10),
            padding: UiRect::axes(px(14), px(8)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(PANEL),
        BorderColor::all(PANEL_EDGE),
        BoxShadow::new(
            Color::srgba(0.0, 0.0, 0.0, 0.35),
            px(0),
            px(3),
            px(0),
            px(10),
        ),
    )
}

/// A row that lays its children out left to right, centred vertically.
pub fn row(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: px(gap),
        ..default()
    }
}

/// A column with a gap between children.
pub fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        ..default()
    }
}

/// Marks a button whose look follows hover and an "active" state.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Styled {
    pub active: bool,
    pub disabled: bool,
}

pub fn button_node() -> Node {
    Node {
        padding: UiRect::axes(px(12), px(6)),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        column_gap: px(6),
        border_radius: BorderRadius::all(px(8)),
        ..default()
    }
}

/// A text button carrying `marker`. Clicks arrive as `Activate` on it.
pub fn button(label: impl Into<String>, size: f32, marker: impl Bundle) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Styled::default(),
        button_node(),
        BackgroundColor(BUTTON),
        marker,
        children![(
            Text::new(label),
            font(size, 600),
            TextColor(TEXT),
            Pickable::IGNORE,
        )],
    )
}

/// A small square button, for steppers and close boxes.
pub fn small_button(label: impl Into<String>, marker: impl Bundle) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Styled::default(),
        Node {
            width: px(34),
            height: px(30),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(7)),
            ..default()
        },
        BackgroundColor(BUTTON),
        marker,
        children![(
            Text::new(label),
            font(19.0, 700),
            TextColor(TEXT),
            Pickable::IGNORE,
        )],
    )
}

pub fn button_color(style: Styled, hovered: bool) -> Color {
    match (style.disabled, style.active, hovered) {
        (true, _, _) => BUTTON_DISABLED,
        (false, true, _) => ACTIVE,
        (false, false, true) => BUTTON_HOVER,
        (false, false, false) => BUTTON,
    }
}

/// Text inside a styled button that keeps its own colour.
#[derive(Component)]
pub struct KeepColor;

/// Keeps every styled button's colours in step with its state.
pub(crate) fn restyle_buttons(
    mut buttons: Query<(&Styled, &Hovered, &mut BackgroundColor, &Children), With<Button>>,
    mut colors: Query<&mut TextColor, Without<KeepColor>>,
) {
    for (style, hovered, mut background, children) in &mut buttons {
        background.set_if_neq(BackgroundColor(button_color(*style, hovered.get())));
        let color = match (style.disabled, style.active) {
            (true, _) => FAINT,
            (false, true) => TEXT_DARK,
            (false, false) => TEXT,
        };
        for child in children {
            if let Ok(mut text) = colors.get_mut(*child) {
                text.set_if_neq(TextColor(color));
            }
        }
    }
}

/// A horizontal bar `fill` (0..1) full, `width` logical pixels wide.
pub fn bar(width: f32, color: Color, marker: impl Bundle) -> impl Bundle {
    (
        Node {
            width: px(width),
            height: px(10),
            border_radius: BorderRadius::all(px(5)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(BAR_BACK),
        Pickable::IGNORE,
        children![(
            Node {
                width: percent(0),
                height: percent(100),
                border_radius: BorderRadius::all(px(5)),
                ..default()
            },
            BackgroundColor(color),
            marker,
            Pickable::IGNORE,
        )],
    )
}

/// A thin separator line.
pub fn divider() -> impl Bundle {
    (
        Node {
            height: px(1),
            width: percent(100),
            margin: UiRect::vertical(px(4)),
            ..default()
        },
        BackgroundColor(PANEL_EDGE),
        Pickable::IGNORE,
    )
}

/// A font with plain (non-emoji) media symbols such as play and pause.
pub fn symbol_font(size: f32) -> TextFont {
    TextFont {
        font: bevy::text::FontSource::families(
            "Apple Symbols, Segoe UI Symbol, DejaVu Sans, sans-serif",
        ),
        font_size: FontSize::Px(size),
        weight: bevy::text::FontWeight(700),
        ..default()
    }
}

/// A button whose label is drawn in [`symbol_font`].
pub fn symbol_button(label: impl Into<String>, size: f32, marker: impl Bundle) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Styled::default(),
        Node {
            min_width: px(40),
            ..button_node()
        },
        BackgroundColor(BUTTON),
        marker,
        children![(
            Text::new(label),
            symbol_font(size),
            TextColor(TEXT),
            Pickable::IGNORE,
        )],
    )
}
