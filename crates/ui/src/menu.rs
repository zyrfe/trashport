//! The menus: the main menu a plain `game` run opens on, new game, load
//! game, join game, and the in-game menu (Esc), with saving and hosting.
//!
//! Menus are this client's own state. They never run the simulation or
//! need a server: what they decide goes out as a [`MenuRequest`], which the
//! game binary turns into a server (a new or loaded game in a save slot) and
//! a connection; joining goes straight to the network
//! ([`net::ClientConnection`]). Slots are read and changed on disk with
//! `save::slots`, which needs no game.
//!
//! Everything works by mouse and by keyboard: Up and Down (and Tab) move
//! the focus between a screen's buttons, Enter or Space presses the focused
//! one, Esc goes back. A screen's first button has the focus when it opens,
//! so the main menu's Enter is Continue, and New game's Enter, Enter starts
//! a game with the name it suggests.
//!
//! The screen is rebuilt when what it shows changes; what is typed lives in
//! [`MenuState`] while it is rebuilt, so typing survives.

use bevy::input_focus::{AutoFocus, FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::text::{EditableText, TextCursorStyle};
use bevy::ui_widgets::{Activate, TextInput};
use net::{ClientConnection, ConnectionStatus, HostLink, JoinCode, NetMode};
use protocol::defs::GameData;
use protocol::save::{SaveCommand, SaveFinished, SaveStatus};
use save::slots::{self, SaveEntry, SaveKind, SavesRoot, SlotEntry, SlotId, SlotState};

use crate::style::*;

/// Which menu shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Screen {
    /// No menu: playing.
    #[default]
    Off,
    Main,
    New,
    Load,
    Join,
    /// The in-game menu.
    Pause,
    /// A game is being started or loaded.
    Starting,
}

/// How the menus can work in this run, set by the game binary.
#[derive(Resource, Clone, Debug)]
pub struct MenuContext {
    /// Where save slots live.
    pub saves: SavesRoot,
    /// This run opened on the main menu (not a dev flag's game), so the
    /// menus can start games.
    pub enabled: bool,
}

impl Default for MenuContext {
    fn default() -> Self {
        Self {
            saves: SavesRoot::from_env(),
            enabled: false,
        }
    }
}

/// What the menus ask the game binary to do.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum MenuRequest {
    /// A new game in a new slot.
    New {
        name: String,
        scenario: Option<String>,
        map: Option<String>,
        guide: bool,
        host: bool,
    },
    /// Load a slot, its latest save or an older one.
    Load {
        slot: String,
        save: SaveKind,
        host: bool,
    },
    /// Leave this game (saving it, if it is ours and has a slot) and go
    /// back to the main menu.
    ToMenu,
    /// Leave the game (saving it, if ours) and quit.
    Quit,
}

/// What the game binary tells the menus back.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum MenuFeedback {
    /// Starting or loading failed; the reason, plainly.
    StartFailed { request: MenuRequest, reason: String },
}

/// What the player typed and chose in the menus.
#[derive(Resource, Clone, Debug, Default)]
pub struct MenuState {
    pub screen: Screen,
    /// New game.
    pub name: String,
    pub scenario: Option<String>,
    pub map: Option<String>,
    pub guide: bool,
    /// Open the game to friends from the start.
    pub host: bool,
    /// Why the last new game or load was refused.
    pub refusal: Option<String>,
    /// Load game: the slots, read when the screen opens and after a change.
    pub slots: Vec<SlotEntry>,
    /// A slot being renamed or duplicated, and the name typed.
    pub editing: Option<(SlotId, EditKind)>,
    pub edit_text: String,
    /// "Delete this slot?" is showing for it.
    pub confirm_delete: Option<SlotId>,
    /// A load that failed, with the slot's older saves to try.
    pub failed: Option<FailedLoad>,
    /// Join game: the code typed.
    pub code: String,
    /// The pause menu's hosting box is open.
    pub hosting: bool,
    /// What is being started, for the Starting screen.
    pub starting: String,
    /// Where the player came from to Load or New: back goes there.
    pub came_from: Option<Screen>,
}

/// Renaming or duplicating a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditKind {
    Rename,
    Duplicate,
}

/// A load that failed, and what else in the slot could be loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct FailedLoad {
    pub slot: SlotId,
    pub name: String,
    pub reason: String,
    pub saves: Vec<SaveEntry>,
}

impl MenuState {
    pub fn open(&self) -> bool {
        self.screen != Screen::Off
    }

    /// Shows `screen`, resetting what belongs to the one left.
    pub fn go(&mut self, screen: Screen, saves: &SavesRoot) {
        if self.screen != screen {
            self.came_from = Some(self.screen);
        }
        self.screen = screen;
        self.confirm_delete = None;
        self.editing = None;
        match screen {
            Screen::Load => {
                self.slots = slots::list_slots(saves);
                self.failed = None;
                self.refusal = None;
            }
            Screen::New => {
                self.refusal = None;
                self.name = suggest_name(saves);
                self.guide = true;
            }
            Screen::Main => {
                self.refusal = None;
                self.failed = None;
            }
            _ => {}
        }
    }
}

/// Silly names for a new slot.
const NAMES: [&str; 8] = [
    "Rustbucket Refuel",
    "The Greasy Halo",
    "Fuel & Fumes",
    "Last Chance Pumps",
    "Dusty Flats Gas & Go",
    "Orbital Pit Stop",
    "The Leaky Nozzle",
    "Crater Corner",
];

/// A name for a new slot that no slot has yet.
pub fn suggest_name(saves: &SavesRoot) -> String {
    let taken = |name: &str| {
        SlotId::from_name(name).is_ok_and(|id| saves.slot_dir(&id).exists())
    };
    let start = (slots::now_secs() / 7) as usize % NAMES.len();
    for round in 1..100 {
        for i in 0..NAMES.len() {
            let base = NAMES[(start + i) % NAMES.len()];
            let name = if round == 1 {
                base.to_owned()
            } else {
                format!("{base} {round}")
            };
            if !taken(&name) {
                return name;
            }
        }
    }
    "Trashport".into()
}

/// Why a name cannot be a new slot's, before trying: empty, too long, no
/// letters, or a slot by that name (or one too close) already.
pub fn name_problem(name: &str, saves: &SavesRoot) -> Option<String> {
    let id = match slots::check_name(name).and_then(SlotId::from_name) {
        Ok(id) => id,
        Err(err) => return Some(err.to_string()),
    };
    let dir = saves.slot_dir(&id);
    if !dir.exists() {
        return None;
    }
    let existing = slots::find_slot(saves, &id)
        .map(|entry| entry.meta.name)
        .unwrap_or_else(|_| id.0.clone());
    Some(if existing == name.trim() {
        format!("A slot named “{existing}” already exists")
    } else {
        format!("“{}” is too close to the slot “{existing}”; choose another name", name.trim())
    })
}

/// "just now", "4 min ago", "2 h ago", "yesterday", "5 days ago".
pub fn ago(then: u64, now: u64) -> String {
    if then == 0 {
        return "never".into();
    }
    let secs = now.saturating_sub(then);
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        86_400..172_800 => "yesterday".into(),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// A slot's details in one line, beside its summary (which already says
/// the class and the day): money and when it was last played.
pub fn slot_line(entry: &SlotEntry, now: u64) -> String {
    let meta = &entry.meta;
    if meta.saved_at == 0 {
        return format!("Not saved yet \u{00B7} made {}", ago(meta.created_at, now));
    }
    let money = protocol::economy::Money(meta.wallet).whole();
    if meta.summary.is_empty() {
        format!("Day {} \u{00B7} {money} \u{00B7} played {}", meta.day, ago(meta.saved_at, now))
    } else {
        format!("{money} \u{00B7} played {}", ago(meta.saved_at, now))
    }
}

/// The slot Continue loads: the most recently played that loads.
pub fn continue_slot(slots: &[SlotEntry]) -> Option<&SlotEntry> {
    slots.iter().find(|s| s.is_ready())
}

// ---------------------------------------------------------------------------
// Components

/// The menu's root: full screen, over everything.
#[derive(Component)]
pub struct MenuRoot;
#[derive(Component)]
pub(crate) struct MenuBody;
/// A button or box the keyboard can reach; the number is its place in the
/// screen's order, counted as the screen is built.
#[derive(Component, Clone, Copy, Debug)]
pub struct MenuItem(pub u32);

static ORDER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The next place in the keyboard's order.
fn next_item() -> MenuItem {
    MenuItem(ORDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}
/// What a menu button does.
#[derive(Component, Clone, Debug, PartialEq)]
pub enum MenuButton {
    Continue,
    NewGame,
    LoadGame,
    JoinGame,
    Quit,
    Back,
    Start,
    Scenario(String),
    Map(Option<String>),
    ToggleGuide,
    ToggleHost,
    LoadSlot(SlotId),
    LoadOlder(SlotId, SaveKind),
    /// Shows the older saves of a slot whose latest will not load.
    Older(SlotId),
    Rename(SlotId),
    Duplicate(SlotId),
    Delete(SlotId),
    DeleteYes(SlotId),
    DeleteNo,
    EditOk,
    EditCancel,
    Join,
    CancelJoin,
    Resume,
    SaveNow,
    Autosave(u32),
    Hosting,
    OpenToFriends,
    CloseToFriends,
    CopyCode,
    ToMenu,
    QuitGame,
}

/// A text box and what it is for.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuText {
    Name,
    Edit,
    Code,
}

/// A line kept up to date without rebuilding the screen.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuLive {
    /// Why the typed name or code will not do.
    Problem,
    /// "Saved 2 min ago".
    SaveStatus,
}

/// The little "Saved" chip in the corner when a save finishes.
#[derive(Component)]
pub(crate) struct SaveChip {
    born: f32,
}

// ---------------------------------------------------------------------------
// Systems

/// The menu's root, empty until a screen shows.
pub(crate) fn spawn_menu(mut commands: Commands) {
    commands.spawn((
        MenuRoot,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            top: px(0),
            bottom: px(0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::NONE),
        GlobalZIndex(60),
        children![(MenuBody, column(0.0), Pickable::IGNORE)],
    ));
}

/// While a menu shows, the keyboard is the menu's: no camera moves, tool
/// keys or shortcuts.
pub(crate) fn menu_capture(menu: Res<MenuState>, mut captured: ResMut<camera::KeyboardCaptured>) {
    if menu.open() && !captured.0 {
        captured.0 = true;
    }
}

/// Esc goes back a screen, closes the in-game menu, or opens it when
/// nothing else would use Esc. Up, Down and Tab move between buttons.
pub(crate) fn menu_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    ctx: Res<MenuContext>,
    mut menu: ResMut<MenuState>,
    status: Option<Res<ConnectionStatus>>,
    selection: Option<Res<buildtools::Selection>>,
    gesture: Option<Res<buildtools::Gesture>>,
    active: Option<Res<buildtools::ActiveTool>>,
    entry: Option<Res<crate::panels::TextEntry>>,
    items: Query<(Entity, &MenuItem)>,
    mut focus: ResMut<InputFocus>,
    mut connection: MessageWriter<ClientConnection>,
) {
    let esc = keys.just_pressed(KeyCode::Escape);
    let in_game = status.as_deref().is_some_and(|s| *s == ConnectionStatus::Connected);
    if menu.open() {
        if esc {
            keys.clear_just_pressed(KeyCode::Escape);
            back(&mut menu, &ctx, in_game, &mut connection);
        }
        // Focus moves over the buttons and boxes, in the order spawned.
        let mut items: Vec<(Entity, u32)> = items.iter().map(|(e, i)| (e, i.0)).collect();
        items.sort_by_key(|(_, i)| *i);
        let order: Vec<Entity> = items.into_iter().map(|(e, _)| e).collect();
        let step = if keys.just_pressed(KeyCode::ArrowDown)
            || (keys.just_pressed(KeyCode::Tab)
                && !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]))
        {
            1
        } else if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::Tab) {
            -1
        } else {
            0
        };
        if step != 0 && !order.is_empty() {
            let at = focus
                .get()
                .and_then(|f| order.iter().position(|e| *e == f));
            let next = match at {
                Some(i) => (i as i32 + step).rem_euclid(order.len() as i32) as usize,
                None if step > 0 => 0,
                None => order.len() - 1,
            };
            focus.set(order[next], FocusCause::Navigated);
            keys.clear_just_pressed(KeyCode::Tab);
        }
        return;
    }
    // Playing: Esc opens the in-game menu when nothing else would use it.
    let busy = entry.is_some_and(|e| e.is_active())
        || selection.is_some_and(|s| s.entity.is_some())
        || gesture.is_some_and(|g| *g != buildtools::Gesture::Idle)
        || active.is_some_and(|a| a.tool != buildtools::Tool::Select);
    if esc && in_game && !busy {
        keys.clear_just_pressed(KeyCode::Escape);
        menu.screen = Screen::Pause;
        menu.hosting = false;
    }
}

/// Esc's meaning on each screen.
fn back(
    menu: &mut MenuState,
    ctx: &MenuContext,
    in_game: bool,
    connection: &mut MessageWriter<ClientConnection>,
) {
    if menu.confirm_delete.take().is_some() || menu.editing.take().is_some() {
        return;
    }
    match menu.screen {
        Screen::Pause => menu.screen = Screen::Off,
        Screen::New | Screen::Load | Screen::Join if ctx.enabled && !in_game => {
            if menu.screen == Screen::Join {
                connection.write(ClientConnection::End);
            }
            menu.go(Screen::Main, &ctx.saves);
        }
        Screen::New | Screen::Load | Screen::Join => menu.screen = Screen::Off,
        Screen::Main | Screen::Starting | Screen::Off => {}
    }
}

/// Keeps what is typed in [`MenuState`], and the problem with it on screen.
pub(crate) fn read_menu_text(
    ctx: Res<MenuContext>,
    mut menu: ResMut<MenuState>,
    boxes: Query<(&MenuText, &EditableText), Changed<EditableText>>,
    mut lines: Query<(&MenuLive, &mut Text, &mut TextColor)>,
) {
    let mut changed = false;
    for (kind, editable) in &boxes {
        let value = editable.value().to_string();
        let field = match kind {
            MenuText::Name => &mut menu.name,
            MenuText::Edit => &mut menu.edit_text,
            MenuText::Code => &mut menu.code,
        };
        if *field != value {
            *field = value;
            changed = true;
        }
    }
    if !changed && !menu.is_changed() {
        return;
    }
    let problem = match menu.screen {
        Screen::New => menu
            .refusal
            .clone()
            .or_else(|| name_problem(&menu.name, &ctx.saves)),
        Screen::Load => menu.editing.as_ref().and_then(|(id, kind)| {
            let same = SlotId::from_name(&menu.edit_text).ok().as_ref() == Some(id);
            match kind {
                EditKind::Rename if same => slots::check_name(&menu.edit_text)
                    .err()
                    .map(|e| e.to_string()),
                _ => name_problem(&menu.edit_text, &ctx.saves),
            }
        }),
        Screen::Join if !menu.code.trim().is_empty() => JoinCode::parse(&menu.code)
            .err()
            .map(|e| e.message()),
        _ => None,
    };
    for (live, mut text, mut color) in &mut lines {
        if *live != MenuLive::Problem {
            continue;
        }
        let line = problem.clone().unwrap_or_default();
        if text.0 != line {
            text.0 = line;
        }
        color.set_if_neq(TextColor(BAD));
    }
}

/// Clicks and key presses on the menus' buttons.
pub(crate) fn on_menu_activate(
    activate: On<Activate>,
    buttons: Query<&MenuButton>,
    ctx: Res<MenuContext>,
    link: Option<Res<HostLink>>,
    clipboard: Option<ResMut<bevy::clipboard::Clipboard>>,
    mut menu: ResMut<MenuState>,
    mut requests: MessageWriter<MenuRequest>,
    mut connection: MessageWriter<ClientConnection>,
    mut save: MessageWriter<SaveCommand>,
    mut explain: MessageWriter<crate::notices::Explain>,
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return;
    };
    let saves = ctx.saves.clone();
    let menu = &mut *menu;
    match button.clone() {
        MenuButton::Continue => {
            let slots = slots::list_slots(&saves);
            if let Some(slot) = continue_slot(&slots) {
                start(
                    menu,
                    &mut requests,
                    format!("Opening “{}”", slot.meta.name),
                    MenuRequest::Load {
                        slot: slot.id.0.clone(),
                        save: SaveKind::Current,
                        host: false,
                    },
                );
            }
        }
        MenuButton::NewGame => menu.go(Screen::New, &saves),
        MenuButton::LoadGame => menu.go(Screen::Load, &saves),
        MenuButton::JoinGame => {
            menu.go(Screen::Join, &saves);
        }
        MenuButton::Quit => {
            requests.write(MenuRequest::Quit);
        }
        MenuButton::Back => {
            let in_game = false;
            back(menu, &ctx, in_game, &mut connection);
        }
        MenuButton::Start => {
            if let Some(problem) = name_problem(&menu.name, &saves) {
                menu.refusal = Some(problem);
                return;
            }
            let name = menu.name.trim().to_owned();
            start(
                menu,
                &mut requests,
                format!("Starting “{name}”"),
                MenuRequest::New {
                    name: name.clone(),
                    scenario: menu.scenario.clone(),
                    map: menu.map.clone(),
                    guide: menu.guide,
                    host: menu.host,
                },
            );
        }
        MenuButton::Scenario(id) => {
            menu.scenario = Some(id);
            menu.refusal = None;
        }
        MenuButton::Map(id) => menu.map = id,
        MenuButton::ToggleGuide => menu.guide = !menu.guide,
        MenuButton::ToggleHost => menu.host = !menu.host,
        MenuButton::LoadSlot(id) => {
            let name = menu
                .slots
                .iter()
                .find(|s| s.id == id)
                .map_or(id.0.clone(), |s| s.meta.name.clone());
            let host = menu.host;
            start(
                menu,
                &mut requests,
                format!("Opening “{name}”"),
                MenuRequest::Load {
                    slot: id.0,
                    save: SaveKind::Current,
                    host,
                },
            );
        }
        MenuButton::LoadOlder(id, kind) => {
            let host = menu.host;
            start(
                menu,
                &mut requests,
                format!("Opening {} of “{}”", kind.label().to_lowercase(), id.0),
                MenuRequest::Load {
                    slot: id.0,
                    save: kind,
                    host,
                },
            );
        }
        MenuButton::Older(id) => {
            if let Some(entry) = menu.slots.iter().find(|s| s.id == id) {
                let reason = match &entry.state {
                    SlotState::Unusable(why) => why.clone(),
                    _ => "Its latest save will not load.".into(),
                };
                menu.failed = Some(FailedLoad {
                    slot: id.clone(),
                    name: entry.meta.name.clone(),
                    reason: format!("“{}”: {reason}", entry.meta.name),
                    saves: slots::saves_in(&entry.dir),
                });
            }
        }
        MenuButton::Rename(id) | MenuButton::Duplicate(id) => {
            let kind = if matches!(button, MenuButton::Rename(_)) {
                EditKind::Rename
            } else {
                EditKind::Duplicate
            };
            let current = menu
                .slots
                .iter()
                .find(|s| s.id == id)
                .map_or(String::new(), |s| s.meta.name.clone());
            menu.edit_text = match kind {
                EditKind::Rename => current,
                EditKind::Duplicate => format!("{current} copy"),
            };
            menu.confirm_delete = None;
            menu.editing = Some((id, kind));
        }
        MenuButton::EditOk => {
            let Some((id, kind)) = menu.editing.clone() else {
                return;
            };
            let result = match kind {
                EditKind::Rename => slots::rename_slot(&saves, &id, &menu.edit_text),
                EditKind::Duplicate => slots::duplicate_slot(&saves, &id, &menu.edit_text),
            };
            match result {
                Ok(_) => {
                    menu.editing = None;
                    menu.slots = slots::list_slots(&saves);
                }
                Err(err) => {
                    explain.write(crate::notices::Explain(err.to_string()));
                }
            };
        }
        MenuButton::EditCancel => menu.editing = None,
        MenuButton::Delete(id) => {
            menu.editing = None;
            menu.confirm_delete = Some(id);
        }
        MenuButton::DeleteNo => menu.confirm_delete = None,
        MenuButton::DeleteYes(id) => {
            menu.confirm_delete = None;
            if let Err(err) = slots::delete_slot(&saves, &id) {
                explain.write(crate::notices::Explain(err.to_string()));
            }
            menu.slots = slots::list_slots(&saves);
            if menu.failed.as_ref().is_some_and(|f| f.slot == id) {
                menu.failed = None;
            }
        }
        MenuButton::Join => match JoinCode::parse(&menu.code) {
            Ok(code) => {
                info!("joining a game by code");
                connection.write(ClientConnection::Start(NetMode::Connect(code)));
            }
            Err(err) => {
                explain.write(crate::notices::Explain(err.message()));
            }
        },
        MenuButton::CancelJoin => {
            connection.write(ClientConnection::End);
        }
        MenuButton::Resume => menu.screen = Screen::Off,
        MenuButton::SaveNow => {
            save.write(SaveCommand::SaveNow);
        }
        MenuButton::Autosave(seconds) => {
            save.write(SaveCommand::SetAutosave { seconds });
        }
        MenuButton::Hosting => menu.hosting = !menu.hosting,
        MenuButton::OpenToFriends => {
            if let Some(link) = &link {
                link.open();
            }
            menu.hosting = true;
        }
        MenuButton::CloseToFriends => {
            if let Some(link) = &link {
                link.close();
            }
        }
        MenuButton::CopyCode => {
            let code = link.as_ref().and_then(|l| l.join_code()).map(|c| c.encode());
            match (code, clipboard) {
                (Some(code), Some(mut clipboard)) => match clipboard.set_text(code) {
                    Ok(()) => explain.write(crate::notices::Explain("Join code copied".into())),
                    Err(err) => explain.write(crate::notices::Explain(format!(
                        "Could not copy the code: {err:?}"
                    ))),
                },
                (None, _) => explain.write(crate::notices::Explain("No code to copy yet".into())),
                (_, None) => explain.write(crate::notices::Explain(
                    "No clipboard here; select the code and copy it by hand".into(),
                )),
            };
        }
        MenuButton::ToMenu => {
            menu.starting = "Saving and returning to the menu".into();
            menu.screen = Screen::Starting;
            requests.write(MenuRequest::ToMenu);
        }
        MenuButton::QuitGame => {
            menu.starting = "Saving and quitting".into();
            menu.screen = Screen::Starting;
            requests.write(MenuRequest::Quit);
        }
    }
}

fn start(
    menu: &mut MenuState,
    requests: &mut MessageWriter<MenuRequest>,
    what: String,
    request: MenuRequest,
) {
    menu.starting = what;
    menu.refusal = None;
    menu.screen = Screen::Starting;
    requests.write(request);
}

/// A failed start goes back where it came from, saying why.
pub(crate) fn hear_feedback(
    ctx: Res<MenuContext>,
    mut feedback: MessageReader<MenuFeedback>,
    mut menu: ResMut<MenuState>,
) {
    for MenuFeedback::StartFailed { request, reason } in feedback.read() {
        warn!("menu: could not start: {reason}");
        match request {
            MenuRequest::New { name, .. } => {
                let name = name.clone();
                menu.go(Screen::New, &ctx.saves);
                menu.name = name;
                menu.refusal = Some(reason.clone());
            }
            MenuRequest::Load { slot, .. } => {
                menu.go(Screen::Load, &ctx.saves);
                let entry = slots::find_slot_named(&ctx.saves, slot).ok();
                menu.failed = Some(FailedLoad {
                    slot: entry.as_ref().map_or(SlotId(slot.clone()), |e| e.id.clone()),
                    name: entry.as_ref().map_or(slot.clone(), |e| e.meta.name.clone()),
                    reason: reason.clone(),
                    saves: entry.as_ref().map_or(Vec::new(), |e| slots::saves_in(&e.dir)),
                });
            }
            MenuRequest::ToMenu | MenuRequest::Quit => {
                menu.screen = Screen::Pause;
                menu.refusal = Some(reason.clone());
            }
        }
    }
}

/// Once connected, the menu gets out of the way; a join that failed stays
/// on the join screen to say why.
pub(crate) fn follow_connection(
    status: Option<Res<ConnectionStatus>>,
    mut menu: ResMut<MenuState>,
) {
    let Some(status) = status else { return };
    if !status.is_changed() {
        return;
    }
    if *status == ConnectionStatus::Connected
        && matches!(menu.screen, Screen::Starting | Screen::Join)
    {
        menu.screen = Screen::Off;
    }
    if let ConnectionStatus::Failed(_) = *status
        && menu.screen == Screen::Starting
    {
        menu.screen = Screen::Join;
    }
}

/// The "Saved" chip in the corner, and a banner when a save fails.
pub(crate) fn show_saves(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut finished: MessageReader<SaveFinished>,
    mut chips: Query<(Entity, &SaveChip, &mut Node, &mut BackgroundColor, &Children)>,
    mut texts: Query<&mut TextColor>,
    mut explain: MessageWriter<crate::notices::Explain>,
) {
    let now = time.elapsed_secs();
    for done in finished.read() {
        let (line, color) = match &done.result {
            Ok(_) => (
                format!("\u{1F4BE} {}", done.reason.label()),
                Color::srgba(0.1, 0.3, 0.18, 0.92),
            ),
            Err(why) => {
                error!("save failed: {why}");
                explain.write(crate::notices::Explain(format!("\u{26A0} The save failed: {why}")));
                (
                    "\u{26A0} Save failed".to_owned(),
                    Color::srgba(0.55, 0.1, 0.08, 0.95),
                )
            }
        };
        for (entity, ..) in &chips {
            commands.entity(entity).despawn();
        }
        commands.spawn((
            SaveChip { born: now },
            Node {
                position_type: PositionType::Absolute,
                right: px(14),
                top: px(150),
                padding: UiRect::axes(px(10), px(4)),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(color),
            GlobalZIndex(21),
            Pickable::IGNORE,
            children![text_colored(line, 13.5, 700, TEXT)],
        ));
    }
    for (entity, chip, _, mut background, children) in &mut chips {
        let age = now - chip.born;
        if age > 3.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let alpha = ((3.0 - age) / 0.8).clamp(0.0, 1.0);
        background.0.set_alpha(0.92 * alpha);
        for child in children {
            if let Ok(mut color) = texts.get_mut(*child) {
                color.0.set_alpha(alpha);
            }
        }
    }
}

/// Keeps "Saved 2 min ago" current on the in-game menu.
pub(crate) fn update_save_line(
    status: Option<Res<SaveStatus>>,
    mut lines: Query<(&MenuLive, &mut Text, &mut TextColor)>,
    mut last: Local<u64>,
) {
    let now = slots::now_secs();
    if *last == now && !status.as_ref().is_some_and(|s| s.is_changed()) {
        return;
    }
    *last = now;
    let (line, tone) = save_line(status.as_deref(), now);
    for (live, mut text, mut color) in &mut lines {
        if *live == MenuLive::SaveStatus {
            if text.0 != line {
                text.0 = line.clone();
            }
            color.set_if_neq(TextColor(tone));
        }
    }
}

/// How saving stands, in one line.
pub fn save_line(status: Option<&SaveStatus>, now: u64) -> (String, Color) {
    let Some(status) = status.filter(|s| s.has_slot()) else {
        return (
            "This game is not saved: it was started without a slot.".into(),
            MUTED,
        );
    };
    if status.saving {
        return ("Saving\u{2026}".into(), TEXT);
    }
    if let Some(error) = &status.last_error {
        return (format!("\u{26A0} The last save failed: {error}"), BAD);
    }
    let autosave = match status.autosave_secs {
        0 => "autosave off".to_owned(),
        s => format!("autosave every {} min", (s + 30) / 60),
    };
    match status.last_saved_at {
        Some(at) => (format!("Saved {} \u{00B7} {autosave}", ago(at, now)), GOOD),
        None => (format!("Not saved yet \u{00B7} {autosave}"), MUTED),
    }
}

// ---------------------------------------------------------------------------
// Drawing

/// What the menu shows, rebuilt when it changes. Typed text is left out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MenuModel {
    screen: Screen,
    scenario: Option<String>,
    map: Option<String>,
    guide: bool,
    host: bool,
    refusal: Option<String>,
    slots: Vec<(SlotId, String, String, Option<String>)>,
    editing: Option<(SlotId, EditKind)>,
    confirm_delete: Option<SlotId>,
    failed: Option<(SlotId, String, Vec<(SaveKind, String)>)>,
    hosting: bool,
    starting: String,
    connection: Option<ConnectionStatus>,
    is_host: bool,
    has_slot: bool,
    reach: Option<(String, Option<String>, Option<String>, Option<String>, bool)>,
    autosave: u32,
    continue_with: Option<(String, String)>,
    enabled: bool,
}

pub(crate) fn refresh_menu(
    mut commands: Commands,
    ctx: Res<MenuContext>,
    menu: Res<MenuState>,
    data: Res<GameData>,
    status: Option<Res<ConnectionStatus>>,
    link: Option<Res<HostLink>>,
    save_status: Option<Res<SaveStatus>>,
    mut roots: Query<(&mut Node, &mut BackgroundColor), With<MenuRoot>>,
    bodies: Query<Entity, With<MenuBody>>,
    mut shown: Local<Option<MenuModel>>,
    mut main_slots: Local<Option<(f32, Vec<SlotEntry>)>>,
    time: Res<Time<Real>>,
) {
    let now = slots::now_secs();
    // The main menu's Continue reads the slots now and then.
    let main_list = if menu.screen == Screen::Main {
        let t = time.elapsed_secs();
        if main_slots.as_ref().is_none_or(|(at, _)| t - at > 2.0) || menu.is_changed() {
            *main_slots = Some((t, slots::list_slots(&ctx.saves)));
        }
        main_slots.as_ref().map(|(_, s)| s.clone()).unwrap_or_default()
    } else {
        Vec::new()
    };
    let reach = link.as_ref().map(|link| {
        let r = link.reachability();
        (
            r.summary(),
            r.next_step(),
            link.internet_code().map(|c| c.encode()),
            link.lan_code().map(|c| c.encode()),
            r.is_open(),
        )
    });
    let model = MenuModel {
        screen: menu.screen,
        scenario: menu.scenario.clone(),
        map: menu.map.clone(),
        guide: menu.guide,
        host: menu.host,
        refusal: menu.refusal.clone(),
        slots: menu
            .slots
            .iter()
            .map(|s| {
                (
                    s.id.clone(),
                    s.meta.name.clone(),
                    format!("{}|{}", s.meta.summary, slot_line(s, now)),
                    match &s.state {
                        SlotState::Unusable(why) => Some(why.clone()),
                        _ => None,
                    },
                )
            })
            .collect(),
        editing: menu.editing.clone(),
        confirm_delete: menu.confirm_delete.clone(),
        failed: menu.failed.as_ref().map(|f| {
            (
                f.slot.clone(),
                f.reason.clone(),
                f.saves
                    .iter()
                    .map(|s| {
                        (
                            s.kind,
                            match &s.info {
                                Ok(info) => format!("Day {} {} \u{00B7} {}", info.day, info.time, ago(info.saved_at, now)),
                                Err(why) => format!("unreadable: {why}"),
                            },
                        )
                    })
                    .collect(),
            )
        }),
        hosting: menu.hosting,
        starting: menu.starting.clone(),
        connection: status.as_deref().cloned(),
        is_host: link.is_some(),
        has_slot: save_status.as_ref().is_some_and(|s| s.has_slot()),
        reach,
        autosave: save_status.as_ref().map_or(0, |s| s.autosave_secs),
        continue_with: continue_slot(&main_list)
            .map(|s| (s.meta.name.clone(), format!("{} \u{00B7} {}", s.meta.summary, slot_line(s, now)))),
        enabled: ctx.enabled,
    };
    if shown.as_ref() == Some(&model) {
        return;
    }
    *shown = Some(model.clone());
    for (mut node, mut background) in &mut roots {
        let display = if model.screen == Screen::Off {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
        // Over the world in game; the whole screen before one.
        let back = if matches!(model.screen, Screen::Pause) {
            Color::srgba(0.02, 0.02, 0.03, 0.55)
        } else {
            Color::srgb(0.11, 0.08, 0.07)
        };
        background.set_if_neq(BackgroundColor(back));
    }
    let Ok(body) = bodies.single() else { return };
    commands.entity(body).despawn_related::<Children>();
    if model.screen == Screen::Off {
        return;
    }
    commands.entity(body).with_children(|parent| {
        let mut panel = parent.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(10),
                width: px(if model.screen == Screen::Load { 760 } else { 560 }),
                max_height: percent(88),
                padding: UiRect::all(px(24)),
                border: UiRect::all(px(1.5)),
                border_radius: BorderRadius::all(px(18)),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            BackgroundColor(PANEL_SOLID),
            BorderColor::all(Color::srgba(1.0, 0.8, 0.4, 0.35)),
            BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.5), px(0), px(8), px(0), px(30)),
        ));
        panel.with_children(|p| match model.screen {
            Screen::Main => main_screen(p, &model),
            Screen::New => new_screen(p, &model, &menu, &data),
            Screen::Load => load_screen(p, &model, &menu, now),
            Screen::Join => join_screen(p, &model, &menu),
            Screen::Pause => pause_screen(p, &model),
            Screen::Starting => {
                p.spawn(text_colored("\u{2699}\u{FE0F} One moment", 13.0, 800, ACTIVE));
                p.spawn(text_colored(format!("{}\u{2026}", model.starting), 22.0, 800, TEXT));
            }
            Screen::Off => {}
        });
    });
}

fn title(p: &mut ChildSpawnerCommands, small: &str, big: &str) {
    p.spawn(text_colored(small.to_uppercase(), 13.0, 800, ACTIVE));
    p.spawn(text_colored(big, 30.0, 900, TEXT));
}

/// A wide menu button; `autofocus` gives it the keyboard when the screen
/// opens.
fn item(
    p: &mut ChildSpawnerCommands,
    label: impl Into<String>,
    detail: Option<String>,
    action: MenuButton,
    primary: bool,
    autofocus: bool,
    disabled: bool,
) {
    let mut button = p.spawn((
        bevy::ui_widgets::Button,
        bevy::picking::hover::Hovered::default(),
        Styled {
            active: primary && !disabled,
            disabled,
        },
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            padding: UiRect::axes(px(16), px(9)),
            border_radius: BorderRadius::all(px(10)),
            ..default()
        },
        BackgroundColor(BUTTON),
        next_item(),
        action,
    ));
    if autofocus {
        button.insert(AutoFocus);
    }
    let label = label.into();
    button.with_children(|b| {
        b.spawn((
            Text::new(label),
            font(19.0, 800),
            TextColor(TEXT),
            Pickable::IGNORE,
        ));
        if let Some(detail) = detail {
            b.spawn((
                Text::new(detail),
                font(13.5, 600),
                TextColor(if primary && !disabled {
                    TEXT_DARK.with_alpha(0.8)
                } else {
                    MUTED
                }),
                KeepColor,
                Pickable::IGNORE,
            ));
        }
    });
}

/// A small button in a row.
fn chip(p: &mut ChildSpawnerCommands, label: impl Into<String>, action: MenuButton, on: bool) {
    chip_with(p, label, action, on, false);
}

/// A small button that takes the keyboard when it appears.
fn chip_focused(p: &mut ChildSpawnerCommands, label: impl Into<String>, action: MenuButton, on: bool) {
    chip_with(p, label, action, on, true);
}

fn chip_with(
    p: &mut ChildSpawnerCommands,
    label: impl Into<String>,
    action: MenuButton,
    on: bool,
    focus: bool,
) {
    let mut chip = p.spawn((
        bevy::ui_widgets::Button,
        bevy::picking::hover::Hovered::default(),
        Styled {
            active: on,
            disabled: false,
        },
        button_node(),
        BackgroundColor(BUTTON),
        next_item(),
        action,
        children![(
            Text::new(label),
            font(14.5, 700),
            TextColor(TEXT),
            Pickable::IGNORE,
        )],
    ));
    if focus {
        chip.insert(AutoFocus);
    }
}

/// A text box.
fn text_box(p: &mut ChildSpawnerCommands, kind: MenuText, value: &str, mono: bool, max: usize) {
    let font = if mono {
        TextFont {
            font: bevy::text::FontSource::families("Menlo, SF Mono, Consolas, monospace"),
            font_size: FontSize::Px(15.0),
            ..default()
        }
    } else {
        font(19.0, 700)
    };
    p.spawn((
        Node {
            width: percent(100),
            padding: UiRect::axes(px(12), px(8)),
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(px(8)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(Color::srgb(0.05, 0.05, 0.06)),
        BorderColor::all(ACTIVE),
        TextInput,
        EditableText {
            max_characters: Some(max),
            allow_newlines: false,
            ..EditableText::new(value)
        },
        TextLayout::no_wrap(),
        font,
        TextColor(TEXT),
        TextCursorStyle::default(),
        kind,
        next_item(),
        AutoFocus,
    ));
}

fn problem_line(p: &mut ChildSpawnerCommands, initial: Option<String>) {
    p.spawn((
        Text::new(initial.unwrap_or_default()),
        font(14.0, 700),
        TextColor(BAD),
        MenuLive::Problem,
        Pickable::IGNORE,
    ));
}

fn row_of(p: &mut ChildSpawnerCommands, f: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn((
        Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            column_gap: px(8),
            row_gap: px(6),
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_children(f);
}

fn main_screen(p: &mut ChildSpawnerCommands, model: &MenuModel) {
    p.spawn(text_colored("TRASHPORT", 46.0, 900, ACTIVE));
    p.spawn(text_colored(
        "A spaceport, eventually. For now, a gas station with ambitions.",
        15.5,
        600,
        MUTED,
    ));
    p.spawn(divider());
    let has_continue = model.continue_with.is_some();
    if let Some((name, line)) = &model.continue_with {
        item(
            p,
            format!("\u{25B6} Continue \u{201C}{name}\u{201D}"),
            Some(line.clone()),
            MenuButton::Continue,
            true,
            true,
            false,
        );
    }
    item(
        p,
        "\u{2728} New game",
        Some("A run-down station of your own, or an empty lot".into()),
        MenuButton::NewGame,
        !has_continue,
        !has_continue,
        false,
    );
    item(p, "\u{1F4C2} Load game", None, MenuButton::LoadGame, false, false, false);
    item(
        p,
        "\u{1F91D} Join game",
        Some("With a code from a friend who is hosting".into()),
        MenuButton::JoinGame,
        false,
        false,
        false,
    );
    item(p, "Quit", None, MenuButton::Quit, false, false, false);
    crate::audio::controls(p);
    p.spawn(text_colored(
        "\u{2191}\u{2193} choose \u{00B7} Enter go \u{00B7} Esc back",
        12.5,
        600,
        FAINT,
    ));
}

fn new_screen(p: &mut ChildSpawnerCommands, model: &MenuModel, menu: &MenuState, data: &GameData) {
    title(p, "New game", "Name your port");
    text_box(p, MenuText::Name, &menu.name, false, slots::MAX_NAME);
    problem_line(p, model.refusal.clone());
    p.spawn(text_colored("STARTING WITH", 12.0, 800, MUTED));
    let chosen = model
        .scenario
        .clone()
        .unwrap_or_else(|| protocol::scenario::INHERITED_STATION.to_owned());
    row_of(p, |r| {
        for scenario in &data.scenarios.scenarios {
            chip(
                r,
                scenario.name.clone(),
                MenuButton::Scenario(scenario.id.clone()),
                scenario.id == chosen,
            );
        }
    });
    if data.maps.len() > 1 {
        p.spawn(text_colored("SITE", 12.0, 800, MUTED));
        row_of(p, |r| {
            for (i, map) in data.maps.iter().enumerate() {
                let on = model.map.as_deref() == Some(map.id.as_str()) || (model.map.is_none() && i == 0);
                let id = if i == 0 { None } else { Some(map.id.clone()) };
                chip(r, map.name.clone(), MenuButton::Map(id), on);
            }
        });
    }
    row_of(p, |r| {
        chip(
            r,
            if model.guide { "\u{2714} Guide on" } else { "Guide off" },
            MenuButton::ToggleGuide,
            model.guide,
        );
        chip(
            r,
            if model.host { "\u{2714} Host for friends" } else { "Host for friends" },
            MenuButton::ToggleHost,
            model.host,
        );
    });
    row_of(p, |r| {
        item(r, "Start", None, MenuButton::Start, true, false, false);
        item(r, "Back", None, MenuButton::Back, false, false, false);
    });
    p.spawn(text_colored("Enter starts \u{00B7} Esc goes back", 12.5, 600, FAINT));
}

fn load_screen(p: &mut ChildSpawnerCommands, model: &MenuModel, menu: &MenuState, now: u64) {
    title(p, "Load game", "Your ports");
    if let Some((slot, reason, saves)) = &model.failed {
        p.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                padding: UiRect::all(px(12)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.55, 0.1, 0.07, 0.45)),
            Pickable::IGNORE,
        ))
        .with_children(|b| {
            b.spawn(text_colored("\u{26A0} That save would not load", 16.0, 800, TEXT));
            b.spawn(text_colored(reason.clone(), 14.0, 600, TEXT));
            if saves.iter().any(|(k, _)| *k != SaveKind::Current) {
                b.spawn(text_colored("Older saves in this slot:", 13.0, 700, MUTED));
                row_of(b, |r| {
                    for (i, (kind, line)) in saves
                        .iter()
                        .filter(|(k, _)| *k != SaveKind::Current)
                        .enumerate()
                    {
                        chip_with(
                            r,
                            format!("{} \u{00B7} {line}", kind.label()),
                            MenuButton::LoadOlder(slot.clone(), *kind),
                            i == 0,
                            i == 0,
                        );
                    }
                });
            } else {
                b.spawn(text_colored("There are no older saves in this slot.", 13.0, 600, MUTED));
            }
        });
    }
    if model.slots.is_empty() {
        p.spawn(text_colored(
            "No saved games yet. Start a new one and it saves here.",
            15.0,
            600,
            MUTED,
        ));
    }
    let mut first = model.failed.is_none();
    for entry in &menu.slots {
        let usable = entry.is_ready();
        let reason = match &entry.state {
            SlotState::Unusable(why) => Some(why.clone()),
            SlotState::Empty => Some("Not saved yet: nothing to load".into()),
            SlotState::Ready => None,
        };
        p.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                padding: UiRect::all(px(10)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            },
            BackgroundColor(INSET),
            Pickable::IGNORE,
        ))
        .with_children(|card| {
            card.spawn(text_colored(
                entry.meta.name.clone(),
                18.0,
                800,
                if usable { TEXT } else { FAINT },
            ));
            if !entry.meta.summary.is_empty() {
                card.spawn(text_colored(entry.meta.summary.clone(), 13.5, 600, MUTED));
            }
            card.spawn(text_colored(slot_line(entry, now), 13.0, 600, if usable { MUTED } else { FAINT }));
            if let Some(reason) = reason {
                card.spawn(text_colored(format!("\u{26D4} {reason}"), 13.0, 700, WARN));
            }
            match (&model.editing, &model.confirm_delete) {
                (Some((id, kind)), _) if *id == entry.id => {
                    card.spawn(text_colored(
                        match kind {
                            EditKind::Rename => "New name:",
                            EditKind::Duplicate => "Name of the copy:",
                        },
                        13.0,
                        700,
                        MUTED,
                    ));
                    text_box(card, MenuText::Edit, &menu.edit_text, false, slots::MAX_NAME);
                    problem_line(card, None);
                    row_of(card, |r| {
                        chip(r, "OK", MenuButton::EditOk, true);

                        chip(r, "Cancel", MenuButton::EditCancel, false);
                    });
                }
                (_, Some(id)) if *id == entry.id => {
                    card.spawn((
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: px(6),
                            padding: UiRect::all(px(8)),
                            border_radius: BorderRadius::all(px(8)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.6, 0.12, 0.08, 0.5)),
                        Pickable::IGNORE,
                    ))
                    .with_children(|c| {
                        c.spawn(text_colored(
                            format!(
                                "Delete \u{201C}{}\u{201D} and every save in it? This cannot be undone.",
                                entry.meta.name
                            ),
                            14.5,
                            700,
                            TEXT,
                        ));
                        row_of(c, |r| {
                            chip(r, "Delete it", MenuButton::DeleteYes(entry.id.clone()), false);
                            chip_focused(r, "Keep it", MenuButton::DeleteNo, true);
                        });
                    });
                }
                _ => {
                    row_of(card, |r| {
                        if usable {
                            let mut load = r.spawn((
                                bevy::ui_widgets::Button,
                                bevy::picking::hover::Hovered::default(),
                                Styled {
                                    active: true,
                                    disabled: false,
                                },
                                button_node(),
                                BackgroundColor(BUTTON),
                                next_item(),
                                MenuButton::LoadSlot(entry.id.clone()),
                                children![(
                                    Text::new("\u{25B6} Load"),
                                    font(14.5, 800),
                                    TextColor(TEXT),
                                    Pickable::IGNORE,
                                )],
                            ));
                            if first {
                                load.insert(AutoFocus);
                                first = false;
                            }
                        } else if !slots::saves_in(&entry.dir).is_empty() {
                            chip(r, "Older saves\u{2026}", MenuButton::Older(entry.id.clone()), false);
                        }
                        chip(r, "Rename", MenuButton::Rename(entry.id.clone()), false);
                        chip(r, "Duplicate", MenuButton::Duplicate(entry.id.clone()), false);
                        chip(r, "Delete", MenuButton::Delete(entry.id.clone()), false);
                    });
                }
            }
        });
    }
    row_of(p, |r| {
        chip(
            r,
            if model.host { "\u{2714} Host for friends" } else { "Host for friends" },
            MenuButton::ToggleHost,
            model.host,
        );
        item(r, "Back", None, MenuButton::Back, false, model.slots.is_empty(), false);
    });
}

fn join_screen(p: &mut ChildSpawnerCommands, model: &MenuModel, menu: &MenuState) {
    title(p, "Join game", "Paste your friend's code");
    let connecting = model.connection == Some(ConnectionStatus::Connecting);
    match &model.connection {
        Some(ConnectionStatus::Connecting) => {
            p.spawn(text_colored(
                "Connecting to the host\u{2026} (up to 15 seconds)",
                17.0,
                700,
                TEXT,
            ));
        }
        Some(ConnectionStatus::Failed(failure)) => {
            p.spawn((
                Node {
                    padding: UiRect::all(px(10)),
                    border_radius: BorderRadius::all(px(8)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.55, 0.1, 0.07, 0.45)),
                Pickable::IGNORE,
                children![text_colored(failure.message(), 15.0, 700, TEXT)],
            ));
        }
        _ => {}
    }
    if !connecting {
        p.spawn(text_colored(
            "It starts with TP1-. Cmd+V or Ctrl+V pastes it.",
            14.0,
            600,
            MUTED,
        ));
        text_box(p, MenuText::Code, &menu.code, true, 200);
        problem_line(p, None);
    }
    row_of(p, |r| {
        if connecting {
            item(r, "Back", None, MenuButton::CancelJoin, false, true, false);
        } else {
            item(r, "Join", None, MenuButton::Join, true, false, false);
            item(r, "Back", None, MenuButton::Back, false, false, false);
        }
    });
}

fn pause_screen(p: &mut ChildSpawnerCommands, model: &MenuModel) {
    title(p, "Game menu", "Paused for you only");
    p.spawn(text_colored(
        "The port keeps running while this menu is open.",
        13.5,
        600,
        MUTED,
    ));
    if let Some(refusal) = &model.refusal {
        p.spawn(text_colored(refusal.clone(), 14.0, 700, BAD));
    }
    item(p, "Resume", None, MenuButton::Resume, true, true, false);
    crate::audio::controls(p);
    if model.is_host {
        p.spawn(divider());
        p.spawn((
            Text::new(""),
            font(14.5, 700),
            TextColor(MUTED),
            MenuLive::SaveStatus,
            Pickable::IGNORE,
        ));
        if model.has_slot {
            row_of(p, |r| {
                chip(r, "\u{1F4BE} Save now", MenuButton::SaveNow, false);
                r.spawn(text_colored("Autosave", 13.5, 700, MUTED));
                for (secs, label) in [(0, "Off"), (60, "1 min"), (300, "5 min"), (600, "10 min")] {
                    chip(r, label, MenuButton::Autosave(secs), model.autosave == secs);
                }
            });
        }
        p.spawn(divider());
        hosting_box(p, model);
    }
    p.spawn(divider());
    let (to_menu, quit) = match (model.is_host, model.has_slot) {
        (true, true) => ("Save and return to menu", "Save and quit"),
        (true, false) => ("Return to menu (not saved)", "Quit (not saved)"),
        (false, _) => ("Leave game", "Leave and quit"),
    };
    item(p, to_menu, None, MenuButton::ToMenu, false, false, false);
    item(p, quit, None, MenuButton::QuitGame, false, false, false);
}

fn hosting_box(p: &mut ChildSpawnerCommands, model: &MenuModel) {
    let Some((summary, next, internet, lan, open)) = &model.reach else {
        return;
    };
    p.spawn(text_colored("\u{1F91D} FRIENDS", 12.5, 800, ACTIVE));
    p.spawn(text_colored(summary.clone(), 15.0, 700, TEXT));
    if let Some(next) = next {
        p.spawn(text_colored(next.clone(), 13.5, 600, MUTED));
    }
    let code = internet.clone().or(lan.clone());
    if let Some(code) = code {
        let label = if internet.is_some() {
            "Join code \u{00B7} works over the internet"
        } else {
            "Join code \u{00B7} works only on your own network (same Wi-Fi or LAN)"
        };
        p.spawn(text_colored(label, 13.0, 800, if internet.is_some() { GOOD } else { WARN }));
        p.spawn((
            Node {
                padding: UiRect::axes(px(10), px(8)),
                border: UiRect::all(px(1.5)),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.04, 0.04, 0.05)),
            BorderColor::all(PANEL_EDGE),
            children![(
                Text::new(code),
                TextFont {
                    font: bevy::text::FontSource::families("Menlo, SF Mono, Consolas, monospace"),
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(TEXT),
            )],
        ));
    }
    row_of(p, |r| {
        if *open {
            if internet.is_some() || lan.is_some() {
                chip(r, "\u{1F4CB} Copy code", MenuButton::CopyCode, true);
            }
            chip(r, "Close to friends", MenuButton::CloseToFriends, false);
        } else {
            chip(r, "Open to friends", MenuButton::OpenToFriends, true);
        }
    });
}

/// Outlines the button the keyboard is on.
pub(crate) fn show_menu_focus(
    focus: Res<InputFocus>,
    mut commands: Commands,
    items: Query<Entity, With<MenuItem>>,
    mut outlined: Local<Option<Entity>>,
) {
    let wanted = focus.get().filter(|e| items.contains(*e));
    if *outlined == wanted {
        return;
    }
    if let Some(old) = outlined.take()
        && let Ok(mut entity) = commands.get_entity(old)
    {
        entity.try_remove::<Outline>();
    }
    if let Some(new) = wanted {
        commands
            .entity(new)
            .try_insert(Outline::new(px(2.5), px(2), Color::srgb(1.0, 0.85, 0.4)));
    }
    *outlined = wanted;
}

/// Enter in a text box does the screen's main thing: start, join, OK.
pub(crate) fn submit_text(
    keys: Res<ButtonInput<KeyCode>>,
    focus: Res<InputFocus>,
    boxes: Query<&MenuText>,
    buttons: Query<(Entity, &MenuButton)>,
    mut commands: Commands,
) {
    if !keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) {
        return;
    }
    let Some(kind) = focus.get().and_then(|e| boxes.get(e).ok()) else {
        return;
    };
    let wanted = match kind {
        MenuText::Name => MenuButton::Start,
        MenuText::Edit => MenuButton::EditOk,
        MenuText::Code => MenuButton::Join,
    };
    if let Some((entity, _)) = buttons.iter().find(|(_, b)| **b == wanted) {
        commands.trigger(Activate { entity });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_plainly() {
        assert_eq!(ago(0, 100), "never");
        assert_eq!(ago(100, 130), "just now");
        assert_eq!(ago(100, 100 + 240), "4 min ago");
        assert_eq!(ago(100, 100 + 7200), "2 h ago");
        assert_eq!(ago(100, 100 + 90_000), "yesterday");
        assert_eq!(ago(100, 100 + 5 * 86_400), "5 days ago");
    }

    #[test]
    fn names_are_checked_like_the_slots_do() {
        let dir = slots::TempDir::new("menu-names");
        let root = dir.root();
        assert!(name_problem("", &root).is_some());
        assert!(name_problem(&"x".repeat(70), &root).is_some());
        assert_eq!(name_problem("Fuel & Fumes", &root), None);
        slots::create_slot(
            &root,
            &save::NewSlot {
                name: "Fuel & Fumes".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(name_problem("Fuel & Fumes", &root).unwrap().contains("already exists"));
        assert!(name_problem("fuel fumes", &root).unwrap().contains("too close"));
        let suggested = suggest_name(&root);
        assert_eq!(name_problem(&suggested, &root), None, "{suggested}");
    }
}
