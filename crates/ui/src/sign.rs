//! The open/closed sign: a little board on a string hanging from a nail at
//! the top of the screen, between the clock and the wallet. It shows the
//! server's `PortSettings::open`, and clicking it asks to turn it over with
//! `EconomyCommand::SetOpen`.
//!
//! It is a toy as much as a switch. It sways a little all the time, swings
//! when the pointer brushes it, and flips over (squashed to nothing across,
//! then out again with the other face) and swings hard when clicked. A
//! change from elsewhere, such as another player, flips it the same way.
//! The flip starts at once on click; if the server ends up disagreeing, the
//! sign flips back to what the server says.
//!
//! The board hangs from a pendulum node twice the height of string and
//! board, centred on the nail, so turning the node about its centre swings
//! the board about the nail.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use protocol::economy::{EconomyCommand, PortSettings};

use crate::style::*;

/// Board size, logical pixels.
const BOARD_W: f32 = 132.0;
const BOARD_H: f32 = 54.0;
/// From the nail down to the top of the board.
const DROP: f32 = 20.0;
/// Where the strings meet the board, either side of the middle.
const SPREAD: f32 = 44.0;
/// The nail, below the top of the screen.
const NAIL_Y: f32 = 3.0;
/// Pivot to the bottom of the board.
const LENGTH: f32 = DROP + BOARD_H;
/// Half a flip, seconds: squash to nothing, then open out.
const HALF_FLIP: f32 = 0.11;
/// Pendulum: stiffness and damping per second, and the idle sway.
const STIFFNESS: f32 = 38.0;
const DAMPING: f32 = 2.4;
const SWAY_DEGREES: f32 = 1.2;
/// Kicks, degrees per second.
const FLIP_KICK: f32 = 260.0;
const BRUSH_KICK: f32 = 70.0;
/// How long an unanswered click keeps the sign on its new face.
const PENDING_SECONDS: f32 = 3.0;

const BOARD_COLOR: Color = Color::srgb(0.96, 0.92, 0.80);
const BOARD_EDGE: Color = Color::srgb(0.36, 0.22, 0.12);
const STRING_COLOR: Color = Color::srgb(0.28, 0.20, 0.14);
const OPEN_COLOR: Color = Color::srgb(0.16, 0.56, 0.24);
const CLOSED_COLOR: Color = Color::srgb(0.80, 0.18, 0.14);

/// The whole sign, shown while there is a port.
#[derive(Component)]
pub struct OpenSign;
/// The part that swings.
#[derive(Component)]
pub(crate) struct SignPendulum;
/// The board: the button, and what the guide outlines.
#[derive(Component)]
pub struct SignBoard;
#[derive(Component)]
pub(crate) struct SignWord;
#[derive(Component)]
pub(crate) struct SignBlurb;
#[derive(Component)]
pub(crate) struct SignCaption;

/// The sign's motion and which face it shows.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct SignState {
    /// The face showing: open or closed.
    pub face: bool,
    /// Asked of the server, not yet heard back, and since when.
    pub pending: Option<(bool, f32)>,
    /// Flip progress in seconds, while turning over to `to`.
    pub flip: Option<(f32, bool)>,
    /// Swing, degrees clockwise, and its rate.
    pub angle: f32,
    pub speed: f32,
    /// Whether the pointer was over it last frame.
    pub brushed: bool,
    /// The face has been set from the server once.
    pub settled: bool,
}

impl Default for SignState {
    fn default() -> Self {
        Self {
            face: true,
            pending: None,
            flip: None,
            angle: 0.0,
            speed: 0.0,
            brushed: false,
            settled: false,
        }
    }
}

impl SignState {
    /// The face it should end up showing, given the server's word.
    pub fn wanted(&self, server: bool) -> bool {
        self.pending.map_or(server, |(open, _)| open)
    }

    /// Turns the sign over to `to`, with a shove.
    pub fn turn(&mut self, to: bool) {
        if self.flip.is_none() && self.face != to {
            self.flip = Some((0.0, to));
            // Swing away from the hand: towards the side it was not hit.
            let side = if self.angle >= 0.0 { 1.0 } else { -1.0 };
            self.speed += FLIP_KICK * side;
        }
    }
}

/// The face's two lines: a small one above and the big word.
pub fn face_text(open: bool) -> (&'static str, &'static str) {
    if open {
        ("come in, we're", "OPEN")
    } else {
        ("sorry, we're", "CLOSED")
    }
}

pub(crate) fn open_sign() -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            top: px(NAIL_Y - LENGTH),
            justify_content: JustifyContent::Center,
            display: Display::None,
            ..default()
        },
        OpenSign,
        Pickable::IGNORE,
        GlobalZIndex(4),
        children![(
            Node {
                width: px(BOARD_W + 8.0),
                height: px(LENGTH * 2.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            UiTransform::IDENTITY,
            SignPendulum,
            Pickable::IGNORE,
            children![
                // The top half: above the nail, off the screen.
                (
                    Node {
                        height: px(LENGTH),
                        ..default()
                    },
                    Pickable::IGNORE,
                ),
                strings(),
                board(),
            ],
        )],
    )
}

/// The nail and two strings down to the board's top corners.
fn strings() -> impl Bundle {
    let length = (SPREAD * SPREAD + DROP * DROP).sqrt();
    let tilt = (SPREAD / DROP).atan();
    let string = move |side: f32| {
        (
            Node {
                position_type: PositionType::Absolute,
                width: px(2.0),
                height: px(length),
                left: px((BOARD_W + 8.0) / 2.0 - 1.0 + side * SPREAD / 2.0),
                top: px(DROP / 2.0 - length / 2.0),
                border_radius: BorderRadius::all(px(1.0)),
                ..default()
            },
            BackgroundColor(STRING_COLOR),
            // Clockwise: the left string leans its foot out to the left.
            UiTransform::from_rotation(Rot2::radians(side * tilt)),
            Pickable::IGNORE,
        )
    };
    (
        Node {
            width: percent(100),
            height: px(DROP),
            ..default()
        },
        Pickable::IGNORE,
        children![
            string(-1.0),
            string(1.0),
            (
                Node {
                    position_type: PositionType::Absolute,
                    width: px(7.0),
                    height: px(7.0),
                    left: px((BOARD_W + 8.0) / 2.0 - 3.5),
                    top: px(-3.5),
                    border_radius: BorderRadius::all(px(4.0)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.55, 0.56, 0.60)),
                BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.4), px(0), px(1), px(0), px(2)),
                Pickable::IGNORE,
            ),
        ],
    )
}

fn board() -> impl Bundle {
    let (blurb, word) = face_text(true);
    (
        bevy::ui_widgets::Button,
        Hovered::default(),
        Node {
            width: px(BOARD_W),
            height: px(BOARD_H),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(3.0)),
            border_radius: BorderRadius::all(px(7.0)),
            ..default()
        },
        BackgroundColor(BOARD_COLOR),
        BorderColor::all(BOARD_EDGE),
        BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.45), px(2), px(5), px(0), px(8)),
        UiTransform::IDENTITY,
        SignBoard,
        children![
            (
                Text::new(blurb),
                font(11.0, 700),
                TextColor(Color::srgb(0.38, 0.30, 0.22)),
                SignBlurb,
                Pickable::IGNORE,
            ),
            (
                Text::new(word),
                font(23.0, 900),
                TextColor(OPEN_COLOR),
                SignWord,
                Pickable::IGNORE,
            ),
            (
                Node {
                    position_type: PositionType::Absolute,
                    top: px(BOARD_H + 4.0),
                    ..default()
                },
                Text::new(""),
                font(12.0, 700),
                TextColor(TEXT),
                TextShadow::default(),
                SignCaption,
                Pickable::IGNORE,
            ),
        ],
    )
}

/// A click on the board asks the server to turn the sign, and turns it now.
pub(crate) fn on_sign_activate(
    activate: On<Activate>,
    boards: Query<(), With<SignBoard>>,
    settings: Option<Res<PortSettings>>,
    time: Res<Time>,
    mut state: ResMut<SignState>,
    mut commands: MessageWriter<EconomyCommand>,
) {
    if !boards.contains(activate.entity) {
        return;
    }
    let Some(settings) = settings else { return };
    let to = !state.wanted(settings.open);
    commands.write(EconomyCommand::SetOpen { open: to });
    state.pending = Some((to, time.elapsed_secs()));
    state.turn(to);
    info!("sign: asked to {}", if to { "open" } else { "close" });
}

/// Follows the server, swings and flips the sign, and draws it.
#[allow(clippy::type_complexity)]
pub(crate) fn animate_sign(
    time: Res<Time>,
    settings: Option<Res<PortSettings>>,
    mut state: ResMut<SignState>,
    mut roots: Query<&mut Node, With<OpenSign>>,
    mut pendulums: Query<&mut UiTransform, (With<SignPendulum>, Without<SignBoard>)>,
    mut boards: Query<(&mut UiTransform, &Hovered), With<SignBoard>>,
    mut words: Query<(&mut Text, &mut TextColor), (With<SignWord>, Without<SignBlurb>)>,
    mut blurbs: Query<&mut Text, (With<SignBlurb>, Without<SignWord>, Without<SignCaption>)>,
    mut captions: Query<
        &mut Text,
        (With<SignCaption>, Without<SignWord>, Without<SignBlurb>),
    >,
) {
    let display = if settings.is_some() {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut roots {
        if node.display != display {
            node.display = display;
        }
    }
    let Some(settings) = settings else {
        state.settled = false;
        return;
    };
    let now = time.elapsed_secs();
    let dt = time.delta_secs().min(0.05);

    // The server's word.
    if !state.settled {
        state.face = settings.open;
        state.settled = true;
    }
    if let Some((asked, since)) = state.pending
        && (asked == settings.open || now - since > PENDING_SECONDS)
    {
        state.pending = None;
    }
    let wanted = state.wanted(settings.open);
    if state.flip.is_none() && state.face != wanted {
        state.turn(wanted);
    }

    // Brushing past it gives it a nudge.
    let hovered = boards.iter().any(|(_, hovered)| hovered.get());
    if hovered && !state.brushed {
        state.speed += BRUSH_KICK * if state.speed >= 0.0 { 1.0 } else { -1.0 };
    }
    state.brushed = hovered;

    // A damped pendulum round a gentle sway.
    let rest = SWAY_DEGREES * (now * 1.3).sin() + 0.5 * SWAY_DEGREES * (now * 2.9).sin();
    let accel = -STIFFNESS * (state.angle - rest) - DAMPING * state.speed;
    state.speed += accel * dt;
    state.angle = (state.angle + state.speed * dt).clamp(-40.0, 40.0);

    // The flip: squash across, change face at the edge, open out.
    let mut across = 1.0;
    if let Some((t, to)) = state.flip {
        let t = t + dt;
        if t < HALF_FLIP {
            across = 1.0 - t / HALF_FLIP;
        } else {
            state.face = to;
            across = ((t - HALF_FLIP) / HALF_FLIP).min(1.0);
        }
        state.flip = (t < HALF_FLIP * 2.0).then_some((t, to));
    }

    for mut transform in &mut pendulums {
        let rotation = Rot2::degrees(state.angle);
        if transform.rotation != rotation {
            transform.rotation = rotation;
        }
    }
    for (mut transform, _) in &mut boards {
        // Never quite flat, so it still reads as a board edge-on.
        let scale = Vec2::new(across.max(0.04), 1.0);
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
    let (blurb, word) = face_text(state.face);
    let color = if state.face { OPEN_COLOR } else { CLOSED_COLOR };
    for (mut text, mut text_color) in &mut words {
        if text.0 != word {
            text.0 = word.to_owned();
        }
        if text_color.0 != color {
            text_color.0 = color;
        }
    }
    for mut text in &mut blurbs {
        if text.0 != blurb {
            text.0 = blurb.to_owned();
        }
    }
    let caption = match (hovered, wanted) {
        (false, _) => "",
        (true, true) => "Click to close: no new ships",
        (true, false) => "Click to open: ships will land",
    };
    for mut text in &mut captions {
        if text.0 != caption {
            text.0 = caption.to_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_shows_its_answer_until_the_server_speaks() {
        let mut state = SignState {
            face: false,
            ..default()
        };
        assert!(!state.wanted(false));
        // Clicked: the sign wants open before the server has heard.
        state.pending = Some((true, 0.0));
        assert!(state.wanted(false));
        state.turn(true);
        let (t, to) = state.flip.expect("it flips");
        assert_eq!((t, to), (0.0, true));
        assert!(state.speed.abs() > 0.0, "and swings");
        // A second turn while flipping does not restart it.
        state.turn(false);
        assert_eq!(state.flip, Some((0.0, true)));
    }

    #[test]
    fn faces_say_open_and_closed() {
        assert_eq!(face_text(true).1, "OPEN");
        assert_eq!(face_text(false).1, "CLOSED");
    }
}
