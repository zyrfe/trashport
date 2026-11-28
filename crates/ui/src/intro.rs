//! The scenario's introduction: a card shown once when a game begins (not
//! when a save is loaded, nor to someone joining a game long under way),
//! with the scenario's name, a few sentences and a "Let's go" button. Esc
//! or Enter dismiss it too. It sits in the middle of the screen over a dim
//! backdrop that keeps clicks off the world, and the game waits, paused,
//! until it is dismissed. With company the game cannot pause, so it runs.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use protocol::clock::{GameClock, GameSpeed, SetSpeed};
use protocol::players::Player;

use crate::style::*;

/// The scenario as this client shows it, from the server's replicated
/// scenario info. Absent until it arrives.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct IntroView {
    pub id: String,
    pub name: String,
    pub text: String,
}

/// Whether the card shows.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct IntroState {
    pub open: bool,
    /// The scenario whose card has been shown, so it shows once.
    pub shown_for: Option<String>,
    /// No card this run (the dev demos build their own port).
    pub suppressed: bool,
    /// `--intro`: keep it open for screenshots, whatever is pressed.
    pub hold: bool,
    /// The speed to go back to once the card closes, while the card holds
    /// the game paused.
    pub resume: Option<GameSpeed>,
}

#[derive(Component)]
pub struct IntroCard;
#[derive(Component)]
pub(crate) struct IntroTitle;
#[derive(Component)]
pub(crate) struct IntroText;
/// "Let's go".
#[derive(Component)]
pub struct IntroGo;

pub(crate) fn intro_card() -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            display: Display::None,
            ..default()
        },
        // The backdrop takes the pointer, so the world waits with the game.
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.35)),
        IntroCard,
        GlobalZIndex(26),
        children![(
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexStart,
                row_gap: px(10),
                width: px(440),
                padding: UiRect::new(px(24), px(24), px(18), px(20)),
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::all(px(16)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.10, 0.09, 0.08, 0.96)),
            BorderColor::all(ACTIVE),
            BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.5), px(0), px(6), px(0), px(24)),
            children![
                text_colored("\u{1F4E6} NEW ARRIVAL", 12.5, 800, ACTIVE),
                (
                    Text::new(""),
                    font(26.0, 900),
                    TextColor(TEXT),
                    IntroTitle,
                    Pickable::IGNORE,
                ),
                (
                    Text::new(""),
                    font(16.0, 550),
                    TextColor(Color::srgb(0.88, 0.86, 0.82)),
                    IntroText,
                    Pickable::IGNORE,
                ),
                (
                    Node {
                        width: percent(100),
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        margin: UiRect::top(px(4)),
                        ..default()
                    },
                    Pickable::IGNORE,
                    children![
                        text_colored("Enter or Esc to close", 12.5, 600, FAINT),
                        (
                            bevy::ui_widgets::Button,
                            bevy::picking::hover::Hovered::default(),
                            Styled {
                                active: true,
                                disabled: false,
                            },
                            Node {
                                padding: UiRect::axes(px(22), px(8)),
                                border_radius: BorderRadius::all(px(9)),
                                ..default()
                            },
                            BackgroundColor(ACTIVE),
                            IntroGo,
                            children![(
                                Text::new("Let's go"),
                                font(17.0, 800),
                                TextColor(TEXT_DARK),
                                Pickable::IGNORE,
                            )],
                        ),
                    ],
                ),
            ],
        )],
    )
}

/// A game older than this, in ticks, when this client first sees it is a
/// loaded save or one long under way: its introduction is not shown.
pub const INTRO_TICKS: u64 = protocol::clock::TICKS_PER_DAY / 4;

/// Opens the card the first time a scenario's introduction arrives, for a
/// game just begun.
pub(crate) fn open_intro(
    view: Option<Res<IntroView>>,
    clock: Option<Res<protocol::clock::GameClock>>,
    mut state: ResMut<IntroState>,
) {
    let Some(view) = view else { return };
    if view.text.is_empty() && view.name.is_empty() {
        return;
    }
    if state.shown_for.as_deref() == Some(view.id.as_str()) {
        return;
    }
    // Wait for the clock, to tell a new game from a loaded one.
    let Some(clock) = clock else {
        if !state.hold {
            return;
        }
        state.shown_for = Some(view.id.clone());
        state.open = true;
        return;
    };
    state.shown_for = Some(view.id.clone());
    let fresh = clock.tick < INTRO_TICKS;
    if (fresh && !state.suppressed) || state.hold {
        state.open = true;
        info!("intro: {}", view.name);
    }
}

/// Esc or Enter closes the card before anything else sees the key.
pub(crate) fn intro_keys(mut keys: ResMut<ButtonInput<KeyCode>>, mut state: ResMut<IntroState>) {
    if !state.open {
        return;
    }
    for key in [KeyCode::Escape, KeyCode::Enter, KeyCode::NumpadEnter] {
        if keys.just_pressed(key) {
            keys.clear_just_pressed(key);
            dismiss(&mut state);
        }
    }
}

fn dismiss(state: &mut IntroState) {
    if state.hold {
        info!("intro: held open by --intro");
        return;
    }
    state.open = false;
}

pub(crate) fn on_intro_activate(
    activate: On<Activate>,
    go: Query<(), With<IntroGo>>,
    mut state: ResMut<IntroState>,
) {
    if go.contains(activate.entity) {
        dismiss(&mut state);
    }
}

/// Pauses the game while the card is open, and puts the speed back when it
/// closes. Only alone: with other players pausing is refused, so the card
/// does not ask.
pub(crate) fn pause_for_intro(
    mut state: ResMut<IntroState>,
    clock: Option<Res<GameClock>>,
    players: Query<(), With<Player>>,
    mut set_speed: MessageWriter<SetSpeed>,
) {
    if state.open && state.resume.is_none() {
        if players.iter().count() > 1 {
            return;
        }
        // A game just begun may not have its first speed request applied
        // yet, so a paused clock resumes at normal speed.
        let resume = clock
            .map(|clock| clock.speed)
            .filter(|speed| *speed != GameSpeed::Paused)
            .unwrap_or(GameSpeed::Normal);
        state.resume = Some(resume);
        set_speed.write(SetSpeed(GameSpeed::Paused));
        info!("intro: paused until dismissed");
    } else if !state.open
        && let Some(resume) = state.resume.take()
    {
        set_speed.write(SetSpeed(resume));
    }
}

/// Shows or hides the card and fills it in.
pub(crate) fn show_intro(
    view: Option<Res<IntroView>>,
    state: Res<IntroState>,
    mut cards: Query<&mut Node, With<IntroCard>>,
    mut titles: Query<&mut Text, (With<IntroTitle>, Without<IntroText>)>,
    mut texts: Query<&mut Text, (With<IntroText>, Without<IntroTitle>)>,
) {
    let changed = state.is_changed() || view.as_ref().is_some_and(|v| v.is_changed());
    if !changed {
        return;
    }
    let shown = state.open && view.is_some();
    for mut node in &mut cards {
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    let Some(view) = view else { return };
    for mut title in &mut titles {
        if title.0 != view.name {
            title.0 = view.name.clone();
        }
    }
    for mut text in &mut texts {
        if text.0 != view.text {
            text.0 = view.text.clone();
        }
    }
}
