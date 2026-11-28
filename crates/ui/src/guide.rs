//! The new-player guide: a compact card on the left, under the port's class
//! chip, listing the goals of the current chapter one at a time.
//!
//! - The chapter's name, then its active steps as a checklist: title, a
//!   progress count with a small bar where the step has one, and the
//!   reward. Done steps stay ticked and struck through; locked ones are only
//!   counted ("and 2 more").
//! - The focused step (the first active one, or the one clicked) shows its
//!   hint, "Show me" when it is about something in the port, and "Skip".
//! - The card collapses to one line, and does so by itself while a panel is
//!   open on the left, so it never covers one. "Skip the guide" asks inline
//!   first. G or the HUD's Guide button hides and shows it, and reopens a
//!   guide that was skipped.
//! - A finished step pops a toast with its reward, one at a time
//!   ([`crate::celebrate`]), and its tick animates in the card. When the
//!   last step is done the card says so once and retires; the class chip is
//!   the long-term goal from then on.
//!
//! The card draws a [`GuideView`], this client's picture of the guide, kept
//! from the server's replicated guide by [`crate::guide_sync`]; what the
//! player does goes out as [`GuideAction`]s, which the same module turns
//! into the server's commands. Where the focused step points is drawn by
//! [`crate::pointer`].

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::text::{Strikethrough, StrikethroughColor};
use bevy::ui_widgets::Activate;
use protocol::coords::TilePos;
use protocol::economy::Money;

use crate::panels::PanelFlags;
use crate::style::*;

/// Card width, logical pixels.
pub const CARD_WIDTH: f32 = 318.0;
/// How long the "guide complete" card stays before it retires, in seconds.
pub const FINISHED_SECONDS: f32 = 9.0;
/// How long a tick takes to pop in, in seconds.
const TICK_SECONDS: f32 = 0.6;

/// A HUD button a step points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HudTarget {
    Staff,
    Research,
    Ledger,
    Rooms,
    Port,
    Overlay,
    /// The open/closed sign.
    Sign,
}

/// A build tool a step points at, with the entry to pick in it, if any.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ToolTarget {
    Floor,
    Wall,
    /// The objects tool, and the object to choose.
    Objects(Option<String>),
    /// The rooms tool, and the room type to choose.
    Rooms(Option<String>),
    Bulldoze,
}

/// A control in an object's inspector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlTarget {
    Price,
    AutoRestock,
    RestockNow,
    LandingFee,
}

/// What a step draws attention to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pointer {
    #[default]
    None,
    /// A placed object, by a tile it covers (with its level).
    Object(TilePos),
    /// Objects of this definition: the nearest one that needs the fix.
    Kind(String),
    Hud(HudTarget),
    Tool(ToolTarget),
    /// A control in an inspector. `object` says whose (a tile or a kind);
    /// without it, the objects the control belongs on are used.
    Control {
        control: ControlTarget,
        object: Option<Box<Pointer>>,
    },
}

impl Pointer {
    /// Whether the step is about something standing in the port, which
    /// "Show me" can take the camera to.
    pub fn is_in_world(&self) -> bool {
        matches!(
            self,
            Pointer::Object(_) | Pointer::Kind(_) | Pointer::Control { .. }
        )
    }
}

/// Where a step is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StepStatus {
    #[default]
    Locked,
    Active,
    Done,
    Skipped,
}

/// One step as this client shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepView {
    pub id: String,
    pub title: String,
    pub hint: String,
    pub status: StepStatus,
    /// Current and target, where the step counts something.
    pub progress: Option<(u32, u32)>,
    pub reward: Money,
    pub pointer: Pointer,
}

/// A chapter of steps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChapterView {
    pub name: String,
    pub steps: Vec<StepView>,
}

impl ChapterView {
    fn finished(&self) -> bool {
        self.steps
            .iter()
            .all(|s| matches!(s.status, StepStatus::Done | StepStatus::Skipped))
    }
}

/// This client's picture of the guide, from the server's replicated guide.
/// Absent when the game has no guide.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct GuideView {
    pub chapters: Vec<ChapterView>,
    /// The player skipped the whole guide; it can be reopened.
    pub dismissed: bool,
}

impl GuideView {
    /// The chapter being worked on: the first one not finished.
    pub fn current_chapter(&self) -> Option<&ChapterView> {
        self.chapters.iter().find(|c| !c.finished())
    }

    /// Every step is done or skipped.
    pub fn finished(&self) -> bool {
        !self.chapters.is_empty() && self.current_chapter().is_none()
    }

    pub fn step(&self, id: &str) -> Option<&StepView> {
        self.chapters
            .iter()
            .flat_map(|c| c.steps.iter())
            .find(|s| s.id == id)
    }

    /// The step in focus: `wanted` if it is active, otherwise the first
    /// active step of the current chapter.
    pub fn focus(&self, wanted: Option<&str>) -> Option<&StepView> {
        let chapter = self.current_chapter()?;
        wanted
            .and_then(|id| {
                chapter
                    .steps
                    .iter()
                    .find(|s| s.id == id && s.status == StepStatus::Active)
            })
            .or_else(|| {
                chapter
                    .steps
                    .iter()
                    .find(|s| s.status == StepStatus::Active)
            })
    }
}

/// What the player does with the guide. Sent to the server as its guide
/// commands by [`crate::guide_sync`].
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub enum GuideAction {
    SkipStep(String),
    SkipGuide,
    Reopen,
}

/// A step the server says is done, for the toast.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct StepDone {
    pub id: String,
    pub title: String,
    pub reward: Money,
}

/// How this client shows the guide.
#[derive(Resource, Clone, Debug, Default)]
pub struct GuideUi {
    /// Hidden with G or the HUD button.
    pub hidden: bool,
    /// Folded to one line.
    pub collapsed: bool,
    /// The step the player clicked.
    pub focus: Option<String>,
    /// `--guide-step`: this step is in focus whatever its state, for
    /// screenshots.
    pub forced_focus: Option<String>,
    /// "Skip the whole guide?" is showing.
    pub confirm_skip: bool,
    /// When the last step was seen done, for the "guide complete" card.
    pub finished_at: Option<f32>,
    /// The guide is complete and the card has said so.
    pub retired: bool,
    /// When each step was first seen done, for its tick.
    pub done_at: HashMap<String, f32>,
    /// Steps seen in each state, to notice them finishing.
    seen: HashMap<String, StepStatus>,
}

impl GuideUi {
    /// The id of the step in focus.
    pub fn focused<'a>(&self, view: &'a GuideView) -> Option<&'a StepView> {
        if let Some(id) = &self.forced_focus
            && let Some(step) = view.step(id)
        {
            return Some(step);
        }
        view.focus(self.focus.as_deref())
    }
}

/// The focused step's pointer, while the guide is showing. Read by
/// [`crate::pointer`].
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct GuideFocus {
    pub step: Option<String>,
    pub pointer: Pointer,
}

#[derive(Component)]
pub struct GuideCard;
#[derive(Component)]
pub(crate) struct GuideBody;
/// The HUD button that shows, hides and reopens the guide.
#[derive(Component)]
pub struct GuideHudButton;
/// Folds or unfolds the card.
#[derive(Component)]
pub struct GuideCollapse;
/// A step's line; clicking it puts it in focus.
#[derive(Component, Clone, Debug)]
pub struct GuideStepButton(pub String);
/// "Show me": the camera goes to what the focused step is about.
#[derive(Component)]
pub struct GuideShowMe;
/// Skips a step.
#[derive(Component, Clone, Debug)]
pub struct GuideSkipStep(pub String);
/// "Skip the guide", which asks first.
#[derive(Component)]
pub struct GuideSkipAll;
#[derive(Component)]
pub struct GuideSkipYes;
#[derive(Component)]
pub struct GuideSkipNo;
/// A step's tick, popping in when it is done.
#[derive(Component)]
pub(crate) struct TickPop(String);

/// What the card shows, rebuilt when it changes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CardModel {
    Hidden,
    Collapsed(String),
    Expanded {
        chapter: String,
        rows: Vec<RowModel>,
        more: usize,
        confirm: bool,
    },
    Finished,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RowModel {
    id: String,
    title: String,
    status: StepStatus,
    progress: Option<(u32, u32)>,
    reward: Money,
    /// The hint and buttons, for the focused step.
    focused: Option<(String, bool)>,
}

/// The one-line form: "Guide: Bring drink prices down · 2/3".
pub fn collapsed_line(view: &GuideView, ui: &GuideUi) -> String {
    match ui.focused(view) {
        Some(step) => match step.progress {
            Some((have, want)) => format!("Guide: {} \u{00B7} {have}/{want}", step.title),
            None => format!("Guide: {}", step.title),
        },
        None if view.finished() => "Guide complete".to_owned(),
        None => "Guide".to_owned(),
    }
}

fn card_model(
    view: Option<&GuideView>,
    ui: &GuideUi,
    left_panel_open: bool,
    now: f32,
) -> CardModel {
    let Some(view) = view else {
        return CardModel::Hidden;
    };
    if ui.hidden || view.dismissed || view.chapters.is_empty() {
        return CardModel::Hidden;
    }
    if view.finished() {
        let fresh = ui
            .finished_at
            .is_some_and(|at| now - at < FINISHED_SECONDS);
        return if ui.retired && !fresh {
            CardModel::Hidden
        } else if left_panel_open {
            CardModel::Collapsed(collapsed_line(view, ui))
        } else {
            CardModel::Finished
        };
    }
    if ui.collapsed || left_panel_open {
        return CardModel::Collapsed(collapsed_line(view, ui));
    }
    let focused = ui.focused(view).map(|s| s.id.clone());
    // The chapter of a step put in focus with `--guide-step`, otherwise the
    // one being worked on.
    let forced_chapter = ui.forced_focus.as_deref().and_then(|id| {
        view.chapters
            .iter()
            .find(|c| c.steps.iter().any(|s| s.id == id))
    });
    let Some(chapter) = forced_chapter.or(view.current_chapter()) else {
        return CardModel::Hidden;
    };
    let rows = chapter
        .steps
        .iter()
        .filter(|s| {
            s.status != StepStatus::Locked || focused.as_deref() == Some(s.id.as_str())
        })
        .map(|s| RowModel {
            id: s.id.clone(),
            title: s.title.clone(),
            status: s.status,
            progress: s.progress,
            reward: s.reward,
            focused: (focused.as_deref() == Some(s.id.as_str()))
                .then(|| (s.hint.clone(), s.pointer.is_in_world())),
        })
        .collect();
    let more = chapter
        .steps
        .iter()
        .filter(|s| s.status == StepStatus::Locked && focused.as_deref() != Some(s.id.as_str()))
        .count();
    CardModel::Expanded {
        chapter: chapter.name.clone(),
        rows,
        more,
        confirm: ui.confirm_skip,
    }
}

/// The card, empty until there is a guide. Placed under the class chip.
pub(crate) fn guide_card() -> impl Bundle {
    (
        GuideCard,
        Node {
            flex_direction: FlexDirection::Column,
            display: Display::None,
            ..default()
        },
        Pickable::IGNORE,
        children![(GuideBody, column(0.0), Pickable::IGNORE)],
    )
}

/// Notices steps finishing, keeps the focus, and works out the pointer.
pub(crate) fn track_guide(
    time: Res<Time<Real>>,
    view: Option<Res<GuideView>>,
    mut ui: ResMut<GuideUi>,
    mut focus: ResMut<GuideFocus>,
) {
    let now = time.elapsed_secs();
    let Some(view) = view else {
        focus.set_if_neq(GuideFocus::default());
        return;
    };
    let first_look = ui.seen.is_empty();
    if view.is_changed() {
        let ui = &mut *ui;
        for step in view.chapters.iter().flat_map(|c| c.steps.iter()) {
            let before = ui.seen.insert(step.id.clone(), step.status);
            let done = step.status == StepStatus::Done;
            if done && before != Some(StepStatus::Done) {
                // Steps already done on joining show ticked, without a pop.
                let at = if first_look { now - TICK_SECONDS } else { now };
                ui.done_at.entry(step.id.clone()).or_insert(at);
            }
        }
        // A focus that is no longer active falls back to the first step.
        if let Some(id) = &ui.focus
            && view.step(id).is_none_or(|s| s.status != StepStatus::Active)
        {
            ui.focus = None;
        }
    }
    if view.finished() {
        if ui.finished_at.is_none() && !ui.retired {
            // A guide finished before this client joined has nothing to
            // say.
            ui.finished_at = Some(if first_look { now - FINISHED_SECONDS } else { now });
        }
    } else if ui.finished_at.is_some() || ui.retired {
        ui.finished_at = None;
        ui.retired = false;
    }
    if let Some(at) = ui.finished_at
        && !ui.retired
        && now - at >= FINISHED_SECONDS
    {
        ui.retired = true;
        info!("guide: complete, the card retires");
    }
    let showing = !ui.hidden && !view.dismissed && !view.finished();
    let wanted = match ui.focused(&view) {
        Some(step) if showing => GuideFocus {
            step: Some(step.id.clone()),
            pointer: step.pointer.clone(),
        },
        // While the card says the guide is complete, the class chip, the
        // goal from now on, is outlined.
        _ if view.finished() && !view.dismissed && !ui.retired && !ui.hidden => GuideFocus {
            step: None,
            pointer: Pointer::Hud(HudTarget::Port),
        },
        _ => GuideFocus::default(),
    };
    focus.set_if_neq(wanted);
}

/// G shows and hides the guide, or reopens it after it was skipped.
pub(crate) fn guide_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    captured: Option<Res<camera::KeyboardCaptured>>,
    view: Option<Res<GuideView>>,
    mut ui: ResMut<GuideUi>,
    mut actions: MessageWriter<GuideAction>,
) {
    if keys.just_pressed(KeyCode::KeyG) && !captured.is_some_and(|c| c.0) {
        toggle(view.as_deref(), &mut ui, &mut actions);
    }
}

/// Shows or hides the card; reopens a skipped guide.
fn toggle(view: Option<&GuideView>, ui: &mut GuideUi, actions: &mut MessageWriter<GuideAction>) {
    let Some(view) = view else { return };
    if view.dismissed {
        actions.write(GuideAction::Reopen);
        ui.hidden = false;
        ui.collapsed = false;
        return;
    }
    if view.finished() && ui.retired {
        // Show the "complete" card again for a moment.
        ui.retired = false;
        ui.hidden = false;
        ui.finished_at = None;
        return;
    }
    ui.hidden = !ui.hidden;
    if !ui.hidden {
        ui.collapsed = false;
    }
    ui.confirm_skip = false;
}

/// Esc first closes the "skip the guide?" question.
pub(crate) fn guide_escape(mut keys: ResMut<ButtonInput<KeyCode>>, mut ui: ResMut<GuideUi>) {
    if ui.confirm_skip && keys.just_pressed(KeyCode::Escape) {
        ui.confirm_skip = false;
        keys.clear_just_pressed(KeyCode::Escape);
    }
}

pub(crate) fn on_guide_activate(
    activate: On<Activate>,
    view: Option<Res<GuideView>>,
    collapses: Query<(), With<GuideCollapse>>,
    steps: Query<&GuideStepButton>,
    skips: Query<&GuideSkipStep>,
    buttons: Query<(
        Has<GuideHudButton>,
        Has<GuideSkipAll>,
        Has<GuideSkipYes>,
        Has<GuideSkipNo>,
        Has<GuideShowMe>,
    )>,
    pointer: Option<Res<crate::pointer::ResolvedPointer>>,
    mut ui: ResMut<GuideUi>,
    mut actions: MessageWriter<GuideAction>,
    mut show: MessageWriter<crate::pointer::ShowMe>,
) {
    let entity = activate.entity;
    if collapses.contains(entity) {
        ui.collapsed = !ui.collapsed;
        ui.confirm_skip = false;
        if ui.hidden {
            ui.hidden = false;
            ui.collapsed = false;
        }
    }
    if let Ok(GuideStepButton(id)) = steps.get(entity) {
        ui.focus = Some(id.clone());
        ui.forced_focus = None;
    }
    if let Ok(GuideSkipStep(id)) = skips.get(entity) {
        actions.write(GuideAction::SkipStep(id.clone()));
        if ui.focus.as_deref() == Some(id) {
            ui.focus = None;
        }
        if ui.forced_focus.as_deref() == Some(id) {
            ui.forced_focus = None;
        }
    }
    let Ok((hud, skip_all, yes, no, show_me)) = buttons.get(entity) else {
        return;
    };
    if hud {
        toggle(view.as_deref(), &mut ui, &mut actions);
    }
    if skip_all {
        ui.confirm_skip = true;
    }
    if no {
        ui.confirm_skip = false;
    }
    if yes {
        ui.confirm_skip = false;
        actions.write(GuideAction::SkipGuide);
    }
    if show_me && pointer.is_some_and(|p| p.object.is_some()) {
        show.write(crate::pointer::ShowMe);
    }
}

/// Rebuilds the card when what it shows changes.
pub(crate) fn refresh_guide_card(
    mut commands: Commands,
    time: Res<Time<Real>>,
    view: Option<Res<GuideView>>,
    ui: Res<GuideUi>,
    panels: PanelFlags,
    mut cards: Query<&mut Node, With<GuideCard>>,
    bodies: Query<Entity, With<GuideBody>>,
    mut shown: Local<Option<CardModel>>,
) {
    let left_panel_open = panels.ledger.0
        || panels.staff.open
        || panels.rooms.open
        || panels.research.open
        || panels.port.open;
    let model = card_model(view.as_deref(), &ui, left_panel_open, time.elapsed_secs());
    if shown.as_ref() == Some(&model) {
        return;
    }
    *shown = Some(model.clone());
    for mut node in &mut cards {
        let display = if model == CardModel::Hidden {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
    }
    let Ok(body) = bodies.single() else { return };
    commands.entity(body).despawn_related::<Children>();
    commands.entity(body).with_children(|parent| match &model {
        CardModel::Hidden => {}
        CardModel::Collapsed(line) => {
            parent.spawn((
                bevy::ui_widgets::Button,
                bevy::picking::hover::Hovered::default(),
                Styled::default(),
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(8),
                    padding: UiRect::axes(px(12), px(5)),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(10)),
                    max_width: px(CARD_WIDTH + 40.0),
                    ..default()
                },
                BackgroundColor(BUTTON),
                BorderColor::all(PANEL_EDGE),
                GuideCollapse,
                children![
                    (
                        Text::new(format!("\u{1F4CB} {line}")),
                        font(14.5, 700),
                        TextColor(TEXT),
                        Pickable::IGNORE,
                    ),
                    (
                        Text::new("\u{25BE}"),
                        symbol_font(16.0),
                        TextColor(MUTED),
                        KeepColor,
                        Pickable::IGNORE,
                    ),
                ],
            ));
        }
        CardModel::Finished => {
            parent.spawn((
                card_frame(),
                children![
                    text_colored("\u{2728} GUIDE COMPLETE", 12.5, 800, ACTIVE),
                    (
                        Text::new(
                            "That's the station sorted. From here the star chip is your goal: \
                             click it to see what the next class needs."
                        ),
                        font(14.5, 600),
                        TextColor(TEXT),
                        Pickable::IGNORE,
                    ),
                ],
            ));
        }
        CardModel::Expanded {
            chapter,
            rows,
            more,
            confirm,
        } => {
            parent
                .spawn(card_frame())
                .with_children(|card| expanded(card, chapter, rows, *more, *confirm));
        }
    });
}

fn card_frame() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(5),
            width: px(CARD_WIDTH),
            padding: UiRect::new(px(12), px(10), px(8), px(10)),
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

fn expanded(
    card: &mut ChildSpawnerCommands,
    chapter: &str,
    rows: &[RowModel],
    more: usize,
    confirm: bool,
) {
    card.spawn((
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            column_gap: px(6),
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                Text::new(format!("\u{1F4CB} {}", chapter.to_uppercase())),
                font(12.5, 800),
                TextColor(ACTIVE),
                Node {
                    flex_shrink: 1.0,
                    ..default()
                },
                Pickable::IGNORE,
            ),
            (
                bevy::ui_widgets::Button,
                bevy::picking::hover::Hovered::default(),
                Styled::default(),
                Node {
                    width: px(26),
                    height: px(22),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(BUTTON),
                GuideCollapse,
                children![(
                    Text::new("\u{25B4}"),
                    symbol_font(17.0),
                    TextColor(TEXT),
                    Pickable::IGNORE,
                )],
            ),
        ],
    ));
    for row in rows {
        step_row(card, row);
    }
    if more > 0 {
        card.spawn(text_colored(
            format!("\u{2026} and {more} more"),
            12.5,
            600,
            FAINT,
        ));
    }
    if confirm {
        card.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(5),
                padding: UiRect::all(px(8)),
                margin: UiRect::top(px(2)),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.6, 0.12, 0.08, 0.5)),
            Pickable::IGNORE,
            children![
                text_colored(
                    "Skip the whole guide? The Guide button brings it back.",
                    13.5,
                    700,
                    TEXT
                ),
                (
                    row(6.0),
                    Pickable::IGNORE,
                    children![
                        button("Skip it", 13.5, GuideSkipYes),
                        button("Keep it", 13.5, GuideSkipNo),
                    ],
                ),
            ],
        ));
    } else {
        card.spawn((
            Node {
                justify_content: JustifyContent::FlexEnd,
                ..default()
            },
            Pickable::IGNORE,
            children![(
                bevy::ui_widgets::Button,
                bevy::picking::hover::Hovered::default(),
                Node {
                    padding: UiRect::axes(px(4), px(1)),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
                GuideSkipAll,
                children![(
                    Text::new("Skip the guide"),
                    font(11.5, 600),
                    TextColor(FAINT),
                    Pickable::IGNORE,
                )],
            )],
        ));
    }
}

fn step_row(card: &mut ChildSpawnerCommands, model: &RowModel) {
    let done = matches!(model.status, StepStatus::Done | StepStatus::Skipped);
    let (mark, mark_color) = match model.status {
        StepStatus::Done => ("\u{2714}", GOOD),
        StepStatus::Skipped => ("\u{2013}", FAINT),
        _ if model.focused.is_some() => ("\u{25B6}", ACTIVE),
        _ => ("\u{25CB}", MUTED),
    };
    let title_color = if done {
        FAINT
    } else if model.focused.is_some() {
        TEXT
    } else {
        Color::srgb(0.86, 0.84, 0.80)
    };
    let mut line = card.spawn((
        bevy::ui_widgets::Button,
        bevy::picking::hover::Hovered::default(),
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(7),
            padding: UiRect::axes(px(4), px(3)),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundColor(if model.focused.is_some() {
            Color::srgba(1.0, 0.8, 0.3, 0.08)
        } else {
            Color::NONE
        }),
        GuideStepButton(model.id.clone()),
    ));
    line.with_children(|line| {
        let mut tick = line.spawn((
            Text::new(mark),
            symbol_font(13.0),
            TextColor(mark_color),
            Node {
                width: px(16),
                ..default()
            },
            UiTransform::IDENTITY,
            Pickable::IGNORE,
        ));
        if model.status == StepStatus::Done {
            tick.insert(TickPop(model.id.clone()));
        }
        let mut title = line.spawn((
            Text::new(model.title.clone()),
            font(14.5, if model.focused.is_some() { 750 } else { 650 }),
            TextColor(title_color),
            Node {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                ..default()
            },
            Pickable::IGNORE,
        ));
        if done {
            title.insert((Strikethrough, StrikethroughColor(FAINT)));
        }
        if let Some((have, want)) = model.progress
            && !done
        {
            line.spawn((
                Node {
                    align_items: AlignItems::FlexEnd,
                    ..column(2.0)
                },
                Pickable::IGNORE,
            ))
            .with_children(|cell| {
                cell.spawn(text_colored(format!("{have}/{want}"), 12.5, 700, TEXT));
                let fill = if want == 0 {
                    1.0
                } else {
                    (have as f32 / want as f32).clamp(0.0, 1.0)
                };
                cell.spawn((
                    Node {
                        width: px(38),
                        height: px(4),
                        border_radius: BorderRadius::all(px(2)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(BAR_BACK),
                    Pickable::IGNORE,
                    children![(
                        Node {
                            width: percent(fill * 100.0),
                            height: percent(100),
                            ..default()
                        },
                        BackgroundColor(ACTIVE),
                        Pickable::IGNORE,
                    )],
                ));
            });
        }
        if model.reward.0 > 0 {
            line.spawn((
                text_colored(
                    format!("+{}", model.reward.whole()),
                    12.5,
                    700,
                    if done { FAINT } else { GOOD },
                ),
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                TextLayout::no_wrap(),
            ));
        }
    });
    let Some((hint, show_me)) = &model.focused else {
        return;
    };
    card.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(5),
            margin: UiRect::new(px(27), px(2), px(0), px(3)),
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_children(|detail| {
        if !hint.is_empty() {
            detail.spawn(text_colored(hint.clone(), 13.5, 500, MUTED));
        }
        detail
            .spawn((row(6.0), Pickable::IGNORE))
            .with_children(|buttons| {
                if *show_me {
                    buttons.spawn(button("\u{1F50D} Show me", 13.0, GuideShowMe));
                }
                buttons.spawn(button("Skip", 13.0, GuideSkipStep(model.id.clone())));
            });
    });
}

/// Pops a tick in when its step has just been done.
pub(crate) fn animate_ticks(
    time: Res<Time<Real>>,
    ui: Res<GuideUi>,
    mut ticks: Query<(&TickPop, &mut UiTransform, &mut TextColor)>,
) {
    let now = time.elapsed_secs();
    for (tick, mut transform, mut color) in &mut ticks {
        let age = ui.done_at.get(&tick.0).map_or(TICK_SECONDS, |at| now - at);
        let t = (age / TICK_SECONDS).clamp(0.0, 1.0);
        // Grows from nothing with an overshoot, flashing gold then green.
        let scale = if t >= 1.0 {
            1.0
        } else {
            t * (1.0 + 0.8 * (t * std::f32::consts::PI).sin())
        };
        let wanted = Vec2::splat(scale.max(0.01));
        if transform.scale != wanted {
            transform.scale = wanted;
        }
        color.set_if_neq(TextColor(crate::hud::mix(ACTIVE, GOOD, t)));
    }
}

/// Keeps the HUD's Guide button lit while the card shows.
pub(crate) fn update_guide_button(
    view: Option<Res<GuideView>>,
    ui: Res<GuideUi>,
    mut buttons: Query<(&mut Styled, &mut Node), With<GuideHudButton>>,
) {
    let has_guide = view.as_ref().is_some_and(|v| !v.chapters.is_empty());
    let showing = view
        .as_ref()
        .is_some_and(|v| !v.dismissed && !ui.hidden && !(v.finished() && ui.retired));
    for (mut style, mut node) in &mut buttons {
        if style.active != showing {
            style.active = showing;
        }
        let display = if has_guide {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(id: &str, status: StepStatus) -> StepView {
        StepView {
            id: id.into(),
            title: format!("Do {id}"),
            status,
            ..default()
        }
    }

    #[test]
    fn focus_falls_to_the_first_active_step() {
        let view = GuideView {
            chapters: vec![
                ChapterView {
                    name: "One".into(),
                    steps: vec![step("a", StepStatus::Done)],
                },
                ChapterView {
                    name: "Two".into(),
                    steps: vec![
                        step("b", StepStatus::Done),
                        step("c", StepStatus::Active),
                        step("d", StepStatus::Active),
                        step("e", StepStatus::Locked),
                    ],
                },
            ],
            dismissed: false,
        };
        assert_eq!(view.current_chapter().unwrap().name, "Two");
        assert_eq!(view.focus(None).unwrap().id, "c");
        assert_eq!(view.focus(Some("d")).unwrap().id, "d");
        assert_eq!(view.focus(Some("e")).unwrap().id, "c");
        let ui = GuideUi::default();
        assert_eq!(collapsed_line(&view, &ui), "Guide: Do c");
    }
}
