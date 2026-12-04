//! The HUD, build toolbar and panels, in Bevy's own UI.
//!
//! - Top middle: the open/closed [`sign`], hanging from a nail; clicking
//!   it turns it over, and no new ship lands while it says closed.
//! - Top left: speed controls, day and time, and the port's class with
//!   progress toward the next ([`hud`]), which opens the [`port`] panel.
//! - Top right: cleanliness, open jobs, known pests, today's profit and the
//!   wallet (which flashes when money moves) in one row; players, the level
//!   and the panel buttons in a compact row under it.
//! - Bottom: the toolbar, a row of choices with costs ([`toolbar`]), and the
//!   room tool's palette and options.
//! - Right: the [`inspector`] for whatever is selected, rooms included
//!   ([`room_panel`]).
//! - Below the top-right buttons: [`ledger`], [`staff`], [`rooms_list`] and
//!   [`research`]. The [`port`] panel opens on the left beneath its class
//!   chip. Management panels open one at a time ([`panels`]).
//! - Under the class chip, the new-player [`guide`]: the current chapter's
//!   goals as a checklist, which folds to one line and steps aside for the
//!   panels on the left (G or the HUD's Guide button hides it). What its
//!   focused step is about is marked in the world or outlined in the HUD
//!   ([`pointer`]). The scenario's introduction shows once at the start
//!   ([`intro`]).
//! - Banners at the top for new trouble ([`notices`]), brief moments for a
//!   new class, finished research or a guide step done ([`celebrate`]), and
//!   the tile field overlay's key, bottom left, while it is on (O or the
//!   HUD button).
//! - Refusals from the server and what a build would do appear next to the
//!   cursor ([`notices`]).
//!
//! - The [`menu`]s: the main menu, new game, load and join, and the in-game
//!   menu (Esc) with saving and hosting.
//!
//! Nothing here blocks: confirmations are drawn inline in the panels, and
//! Esc backs out one step at a time ([`panels`]).

mod audio;
mod cabinet;
mod blueprint;
pub mod celebrate;
pub mod guide;
pub mod guide_sync;
pub mod hud;
pub mod inspector;
pub mod intro;
pub mod ledger;
pub mod menu;
pub mod notices;
pub mod panels;
pub mod pointer;
pub mod port;
pub mod price_slider;
pub mod restock_slider;
pub mod research;
pub mod room_panel;
pub mod rooms_list;
pub mod sign;
pub mod staff;
pub mod style;
pub mod toolbar;

use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::PointerId;
use bevy::prelude::*;
use camera::PointerOverUi;

pub use celebrate::LastCelebration;
pub use inspector::{InspectorPanel, InspectorPlugin, PanelShape};
pub use ledger::{LedgerOpen, LedgerPeriodChoice};
pub use notices::{Explain, LastAlert, LastNotice};
pub use panels::{
    InlineConfirm, PanelKind, PortPanelState, ResearchPanelState, RoomSort, RoomsListState,
    TextEntry,
};
pub use staff::StaffPanelState;

/// Scale of the whole interface over logical pixels.
pub const UI_SCALE: f32 = 1.2;

pub struct UiPlugin;

/// The UI systems that read Esc and typing before the build tools do.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct UiInputSystems;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        blueprint::install(app);
        app.add_plugins(InspectorPlugin)
            // Everything a little larger than Bevy's 1:1, for a game that is
            // played maximized and read at a glance.
            .insert_resource(UiScale(UI_SCALE))
            .init_resource::<hud::MoneyFlash>()
            .init_resource::<LedgerOpen>()
            .init_resource::<LedgerPeriodChoice>()
            .init_resource::<LastNotice>()
            .init_resource::<LastAlert>()
            .init_resource::<LastCelebration>()
            .init_resource::<notices::AlertMemory>()
            .init_resource::<StaffPanelState>()
            .init_resource::<RoomsListState>()
            .init_resource::<ResearchPanelState>()
            .init_resource::<PortPanelState>()
            .init_resource::<panels::PanelStack>()
            .init_resource::<guide::GuideUi>()
            .init_resource::<guide::GuideFocus>()
            .init_resource::<pointer::ResolvedPointer>()
            .init_resource::<intro::IntroState>()
            .init_resource::<sign::SignState>()
            .init_resource::<celebrate::StepToasts>()
            .init_resource::<notices::TrafficMemory>()
            .init_resource::<menu::MenuState>()
            .init_resource::<menu::MenuContext>()
            .init_resource::<bevy::input_focus::InputFocus>()
            .add_message::<menu::MenuRequest>()
            .add_message::<menu::MenuFeedback>()
            .add_observer(menu::on_menu_activate)
            .add_observer(audio::activate)
            .add_systems(Update, audio::labels)
            .add_message::<Explain>()
            .add_message::<guide::GuideAction>()
            .add_message::<guide::StepDone>()
            .add_message::<pointer::ShowMe>()
            .add_plugins(guide_sync::GuideSyncPlugin)
            .add_systems(Startup, (spawn_hud, pointer::spawn_pointer, menu::spawn_menu))
            .add_observer(guide::on_guide_activate)
            .add_observer(intro::on_intro_activate)
            .add_observer(sign::on_sign_activate)
            .add_observer(hud::on_hud_activate)
            .add_observer(staff::on_staff_activate)
            .add_observer(toolbar::on_toolbar_activate)
            .add_observer(ledger::on_ledger_activate)
            .add_observer(rooms_list::on_rooms_list_activate)
            .add_observer(research::on_research_activate)
            .add_observer(port::on_port_activate)
            .add_systems(
                PreUpdate,
                track_pointer_over_ui.after(bevy::picking::PickingSystems::Hover),
            )
            .configure_sets(Update, UiInputSystems.before(buildtools::BuildToolSystems))
            .add_systems(
                Update,
                (
                    panels::type_into_entry,
                    menu::menu_capture,
                    intro::intro_keys,
                    guide::guide_escape,
                    panels::keep_one_panel,
                    panels::handle_escape,
                    menu::menu_keys,
                )
                    .chain()
                    .in_set(UiInputSystems),
            )
            .add_systems(
                Update,
                (
                    hud::update_clock,
                    hud::update_players,
                    hud::update_level_text,
                    hud::update_connection_text,
                    hud::update_wallet,
                    hud::update_class_chip,
                    toolbar::update_tool_buttons,
                    toolbar::rebuild_choices,
                    toolbar::update_tool_hint.after(buildtools::BuildToolSystems),
                    toolbar::update_choice_buttons.after(buildtools::BuildToolSystems),
                    hud::update_mess_readouts,
                    hud::update_traffic_chip,
                    sign::animate_sign,
                    notices::show_cursor_label.after(buildtools::BuildToolSystems),
                    style::restyle_buttons,
                )
                    .after(UiInputSystems),
            )
            .add_systems(
                Update,
                (
                    (ledger::show_ledger, ledger::update_ledger).chain(),
                    (notices::show_rejections, notices::fade_notices).chain(),
                    (notices::raise_alerts, notices::fade_alerts).chain(),
                    (celebrate::celebrate, celebrate::fade_celebrations).chain(),
                    (
                        staff::show_staff_panel,
                        staff::rebuild_roster,
                        staff::refresh_staff_panel,
                    )
                        .chain(),
                    (rooms_list::show_rooms_list, rooms_list::update_rooms_list).chain(),
                    (
                        research::show_research_panel,
                        research::refresh_research_panel,
                    )
                        .chain(),
                    (port::show_port_panel, port::refresh_port_panel).chain(),
                    (hud::overlay_hotkey, notices::show_overlay_legend).chain(),
                    hud::pause_hotkey,
                    notices::traffic_alerts.after(notices::raise_alerts),
                )
                    .after(UiInputSystems),
            )
            .add_systems(
                Update,
                (
                    (
                        guide::guide_hotkey,
                        guide::track_guide,
                        guide::refresh_guide_card,
                        guide::animate_ticks,
                        guide::update_guide_button,
                    )
                        .chain(),
                    (intro::open_intro, intro::pause_for_intro, intro::show_intro).chain(),
                    (
                        menu::hear_feedback,
                        menu::follow_connection,
                        menu::read_menu_text,
                        menu::refresh_menu,
                        menu::submit_text,
                        menu::show_menu_focus,
                        menu::update_save_line,
                    )
                        .chain(),
                    menu::show_saves,
                    celebrate::celebrate_steps.before(celebrate::fade_celebrations),
                    celebrate::shield_labels.after(celebrate::fade_celebrations),
                    (
                        pointer::resolve_pointer,
                        pointer::apply_show_me,
                        pointer::draw_pointer,
                    )
                        .chain()
                        .after(guide::track_guide)
                        .after(buildtools::BuildToolSystems)
                        .after(camera::CameraSystems),
                )
                    .after(UiInputSystems),
            );
    }
}

fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        Node {
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        Pickable::IGNORE,
        children![hud::top_bar(), toolbar::bottom_bar()],
    ));
    commands.spawn(ledger::ledger_panel());
    commands.spawn(staff::staff_panel());
    commands.spawn(rooms_list::rooms_list_panel());
    commands.spawn(research::research_panel());
    commands.spawn(port::port_panel());
    commands.spawn(notices::overlay_legend());
    commands.spawn(notices::cursor_label());
    commands.spawn(sign::open_sign());
    commands.spawn(intro::intro_card());
}

/// World input ignores the pointer while it is over a panel or button.
fn track_pointer_over_ui(
    hover: Option<Res<HoverMap>>,
    nodes: Query<(), With<Node>>,
    mut over: ResMut<PointerOverUi>,
) {
    let value = hover
        .as_ref()
        .and_then(|map| map.get(&PointerId::Mouse))
        .is_some_and(|hits| hits.keys().any(|entity| nodes.contains(*entity)));
    over.set_if_neq(PointerOverUi(value));
}

#[cfg(test)]
mod tests;
