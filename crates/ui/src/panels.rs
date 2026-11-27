//! The panels opened from the HUD share the screen one at a time, and Esc
//! backs out of the interface a step at a time:
//!
//! 1. a name being typed is dropped,
//! 2. an inline confirmation (delete a room, demolish, fire) is dismissed,
//! 3. the panel opened last is closed,
//! 4. and only then do the build tools see Esc: the selection, a drag, the
//!    tool, in that order.
//!
//! A consumed Esc is taken out of [`ButtonInput`] so nothing after it sees it.

use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use camera::KeyboardCaptured;
use protocol::rooms::{MAX_ROOM_NAME, RoomCommand, RoomId};

use crate::ledger::LedgerOpen;
use crate::staff::StaffPanelState;

/// The panels opened from the HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelKind {
    Ledger,
    Staff,
    Rooms,
    Research,
    Port,
}

impl PanelKind {
    pub const ALL: [PanelKind; 5] = [
        PanelKind::Ledger,
        PanelKind::Staff,
        PanelKind::Rooms,
        PanelKind::Research,
        PanelKind::Port,
    ];
}

/// Whether the rooms list is open, and how it is sorted.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomsListState {
    pub open: bool,
    pub sort: RoomSort,
}

/// How the rooms list is sorted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RoomSort {
    /// Best takings today first.
    #[default]
    Takings,
    Quality,
    Name,
}

/// Whether the research panel is open.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResearchPanelState {
    pub open: bool,
}

/// Whether the port panel is open.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortPanelState {
    pub open: bool,
}

/// Inline confirmations in the inspector.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InlineConfirm {
    /// "Demolish for a half refund?"
    pub demolish: bool,
    /// "Undesignate this room?"
    pub delete_room: bool,
    /// The room type list under "Change type" is open.
    pub change_type: bool,
}

/// Every panel's open state, as one system parameter.
#[derive(SystemParam)]
pub struct Panels<'w> {
    pub ledger: ResMut<'w, LedgerOpen>,
    pub staff: ResMut<'w, StaffPanelState>,
    pub rooms: ResMut<'w, RoomsListState>,
    pub research: ResMut<'w, ResearchPanelState>,
    pub port: ResMut<'w, PortPanelState>,
}

impl Panels<'_> {
    pub fn is_open(&self, kind: PanelKind) -> bool {
        match kind {
            PanelKind::Ledger => self.ledger.0,
            PanelKind::Staff => self.staff.open,
            PanelKind::Rooms => self.rooms.open,
            PanelKind::Research => self.research.open,
            PanelKind::Port => self.port.open,
        }
    }

    /// Opens or closes one panel, touching its resource only on a change.
    pub fn set(&mut self, kind: PanelKind, open: bool) {
        if self.is_open(kind) == open {
            return;
        }
        match kind {
            PanelKind::Ledger => self.ledger.0 = open,
            PanelKind::Staff => {
                self.staff.open = open;
                self.staff.confirm_fire = None;
            }
            PanelKind::Rooms => self.rooms.open = open,
            PanelKind::Research => self.research.open = open,
            PanelKind::Port => self.port.open = open,
        }
    }

    pub fn toggle(&mut self, kind: PanelKind) {
        let open = !self.is_open(kind);
        self.set(kind, open);
    }
}

/// Every panel's open state, read only.
#[derive(SystemParam)]
pub struct PanelFlags<'w> {
    pub ledger: Res<'w, LedgerOpen>,
    pub staff: Res<'w, StaffPanelState>,
    pub rooms: Res<'w, RoomsListState>,
    pub research: Res<'w, ResearchPanelState>,
    pub port: Res<'w, PortPanelState>,
}

/// The open panels, oldest first.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelStack(pub Vec<PanelKind>);

/// Keeps one panel open at a time: when another opens, the rest close.
pub(crate) fn keep_one_panel(mut panels: Panels, mut stack: ResMut<PanelStack>) {
    let open: Vec<PanelKind> = PanelKind::ALL
        .into_iter()
        .filter(|kind| panels.is_open(*kind))
        .collect();
    stack.0.retain(|kind| open.contains(kind));
    for kind in &open {
        if !stack.0.contains(kind) {
            stack.0.push(*kind);
        }
    }
    while stack.0.len() > 1 {
        let older = stack.0.remove(0);
        panels.set(older, false);
    }
}

/// A name being typed.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEntry {
    pub target: Option<EntryTarget>,
    pub text: String,
}

/// What a typed name is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryTarget {
    RenameRoom(RoomId),
}

impl TextEntry {
    pub fn start(&mut self, target: EntryTarget, text: impl Into<String>) {
        self.target = Some(target);
        self.text = text.into();
    }

    pub fn is_active(&self) -> bool {
        self.target.is_some()
    }
}

/// Types into the active [`TextEntry`]: letters, Backspace, Enter to send,
/// Esc to drop. While it is active the keyboard belongs to it.
pub(crate) fn type_into_entry(
    mut entry: ResMut<TextEntry>,
    mut typed: MessageReader<KeyboardInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut captured: ResMut<KeyboardCaptured>,
    mut rename: MessageWriter<RoomCommand>,
) {
    captured.set_if_neq(KeyboardCaptured(entry.is_active()));
    let Some(target) = entry.target else {
        typed.clear();
        return;
    };
    for input in typed.read() {
        if input.state != ButtonState::Pressed {
            continue;
        }
        match &input.logical_key {
            Key::Enter => {
                let text = entry.text.trim().to_owned();
                if !text.is_empty() {
                    match target {
                        EntryTarget::RenameRoom(room) => {
                            rename.write(RoomCommand::Rename { room, name: text });
                        }
                    }
                }
                entry.target = None;
            }
            Key::Escape => entry.target = None,
            Key::Backspace => {
                entry.text.pop();
            }
            Key::Space => push_char(&mut entry.text, ' '),
            Key::Character(chars) => {
                for c in chars.chars() {
                    push_char(&mut entry.text, c);
                }
            }
            _ => {}
        }
        if entry.target.is_none() {
            break;
        }
    }
    // The keys typed are not shortcuts.
    keys.clear_just_pressed(KeyCode::Escape);
    keys.clear_just_pressed(KeyCode::Enter);
    captured.set_if_neq(KeyboardCaptured(entry.is_active()));
}

fn push_char(text: &mut String, c: char) {
    if !c.is_control() && text.chars().count() < MAX_ROOM_NAME {
        text.push(c);
    }
}

/// Esc closes the newest thing first; see the module docs.
pub(crate) fn handle_escape(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    entry: Res<TextEntry>,
    mut confirm: ResMut<InlineConfirm>,
    mut panels: Panels,
    stack: Res<PanelStack>,
) {
    if entry.is_active() || !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    let consumed = if *confirm != InlineConfirm::default() {
        *confirm = InlineConfirm::default();
        true
    } else if panels.staff.confirm_fire.is_some() {
        panels.staff.confirm_fire = None;
        true
    } else if let Some(kind) = stack
        .0
        .last()
        .copied()
        .or_else(|| PanelKind::ALL.into_iter().find(|k| panels.is_open(*k)))
    {
        panels.set(kind, false);
        true
    } else {
        false
    };
    if consumed {
        keys.clear_just_pressed(KeyCode::Escape);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<KeyboardCaptured>()
            .init_resource::<LedgerOpen>()
            .init_resource::<StaffPanelState>()
            .init_resource::<RoomsListState>()
            .init_resource::<ResearchPanelState>()
            .init_resource::<PortPanelState>()
            .init_resource::<PanelStack>()
            .init_resource::<InlineConfirm>()
            .init_resource::<TextEntry>()
            .add_message::<KeyboardInput>()
            .add_message::<RoomCommand>()
            .add_systems(
                Update,
                (type_into_entry, keep_one_panel, handle_escape).chain(),
            );
        app.update();
        app
    }

    #[test]
    fn opening_a_panel_closes_the_one_before() {
        let mut app = app();
        app.world_mut().resource_mut::<ResearchPanelState>().open = true;
        app.update();
        app.world_mut().resource_mut::<RoomsListState>().open = true;
        app.update();
        assert!(app.world().resource::<RoomsListState>().open);
        assert!(!app.world().resource::<ResearchPanelState>().open);
        assert_eq!(app.world().resource::<PanelStack>().0, [PanelKind::Rooms]);
    }
}
