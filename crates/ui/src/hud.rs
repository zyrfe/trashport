//! The top bar: speed controls, day and time on the left; players, level,
//! today's profit, the wallet and the ledger button on the right. The
//! balance flashes and shows the change when money moves.

use bevy::prelude::*;
use bevy_replicon::prelude::ClientState;
use camera::{FocusCamera, ViewLevel};
use net::LocalPlayer;
use protocol::clock::{GameClock, GameSpeed, SetSpeed};
use protocol::economy::{Ledger, Money, Wallet};
use protocol::players::{MAX_PLAYERS, Player};

use crate::style::*;

#[derive(Component)]
pub(crate) struct ClockText;
#[derive(Component)]
pub(crate) struct DayText;
#[derive(Component)]
pub(crate) struct SpeedButton(pub GameSpeed);
#[derive(Component)]
pub(crate) struct PlayerList;
#[derive(Component)]
pub(crate) struct LevelText;
#[derive(Component)]
pub(crate) struct LevelButton(pub i8);
#[derive(Component)]
pub(crate) struct ConnectionText;
#[derive(Component)]
pub(crate) struct BalanceText;
#[derive(Component)]
pub(crate) struct BalanceDelta;
#[derive(Component)]
pub(crate) struct ProfitText;
#[derive(Component)]
pub(crate) struct LedgerButton;
#[derive(Component)]
pub struct StaffButton;
#[derive(Component)]
pub struct OverlayButton;
#[derive(Component)]
pub struct RoomsButton;
#[derive(Component)]
pub struct ResearchButton;
/// The port's class in the HUD; opens the port panel.
#[derive(Component)]
pub struct ClassChip;
#[derive(Component)]
pub(crate) struct ClassText;
#[derive(Component)]
pub(crate) struct ClassHint;
#[derive(Component)]
pub(crate) struct ClassBar;
#[derive(Component)]
pub(crate) struct CleanText;
#[derive(Component)]
pub(crate) struct JobsChip;
#[derive(Component)]
pub(crate) struct JobsText;
#[derive(Component)]
pub(crate) struct PestChip;
#[derive(Component)]
pub(crate) struct PestText;
/// Ships circling for a pad, shown only while any are.
#[derive(Component)]
pub struct CirclingChip;
#[derive(Component)]
pub(crate) struct CirclingText;

/// How the balance last changed, for the flash.
#[derive(Resource, Default)]
pub(crate) struct MoneyFlash {
    last: Option<Money>,
    /// Change summed over a burst of transactions.
    burst: Money,
    changed_at: f32,
}

const FLASH_SECONDS: f32 = 2.2;

pub(crate) fn top_bar() -> impl Bundle {
    (
        Node {
            width: percent(100),
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::FlexStart,
            padding: UiRect::all(px(10)),
            column_gap: px(10),
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FlexStart,
                    row_gap: px(6),
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    (
                        panel(),
                        children![
                            symbol_button("\u{2759}\u{2759}", 17.0, SpeedButton(GameSpeed::Paused)),
                            symbol_button("\u{25B6}", 17.0, SpeedButton(GameSpeed::Normal)),
                            symbol_button("\u{25B6}\u{25B6}", 17.0, SpeedButton(GameSpeed::Fast)),
                            symbol_button(
                                "\u{25B6}\u{25B6}\u{25B6}",
                                17.0,
                                SpeedButton(GameSpeed::Fastest)
                            ),
                            (
                                Node {
                                    width: px(1),
                                    height: px(26),
                                    margin: UiRect::horizontal(px(4)),
                                    ..default()
                                },
                                BackgroundColor(PANEL_EDGE),
                                Pickable::IGNORE,
                            ),
                            (text_colored("Day 1", 22.0, 600, TEXT), DayText),
                            (text_colored("06:00", 22.0, 700, ACTIVE), ClockText),
                        ],
                    ),
                    class_chip(),
                    crate::guide::guide_card(),
                ],
            ),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FlexEnd,
                    row_gap: px(6),
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    (
                        panel(),
                        children![
                            (text_colored("", 17.0, 600, WARN), ConnectionText),
                            chip("CLEAN", (text_colored("--", 18.0, 700, TEXT), CleanText)),
                            (
                                column(0.0),
                                JobsChip,
                                Pickable::IGNORE,
                                children![
                                    text_colored("JOBS", 11.5, 700, MUTED),
                                    (text_colored("0", 18.0, 700, TEXT), JobsText),
                                ],
                            ),
                            (
                                Node {
                                    flex_direction: FlexDirection::Column,
                                    display: Display::None,
                                    ..default()
                                },
                                PestChip,
                                Pickable::IGNORE,
                                children![
                                    text_colored("PESTS", 11.5, 700, MUTED),
                                    (text_colored("", 18.0, 700, BAD), PestText),
                                ],
                            ),
                            (
                                Node {
                                    flex_direction: FlexDirection::Column,
                                    display: Display::None,
                                    ..default()
                                },
                                CirclingChip,
                                Pickable::IGNORE,
                                children![
                                    text_colored("PADS FULL", 11.5, 700, MUTED),
                                    (text_colored("", 18.0, 700, WARN), CirclingText),
                                ],
                            ),
                            chip("TODAY", (text_colored("+0 cr", 18.0, 700, GOOD), ProfitText)),
                            separator(),
                            (
                                Node {
                                    flex_direction: FlexDirection::Column,
                                    align_items: AlignItems::FlexEnd,
                                    min_width: px(140),
                                    ..default()
                                },
                                Pickable::IGNORE,
                                children![
                                    (text_colored("\u{1F4B0} --", 25.0, 800, TEXT), BalanceText),
                                    (text_colored("", 14.0, 700, GOOD), BalanceDelta),
                                ],
                            ),
                        ],
                    ),
                    (
                        Node {
                            padding: UiRect::axes(px(8), px(5)),
                            column_gap: px(5),
                            ..panel_node()
                        },
                        BackgroundColor(PANEL),
                        BorderColor::all(PANEL_EDGE),
                        children![
                            (row(5.0), PlayerList, Pickable::IGNORE),
                            separator(),
                            (text_colored("Level 0", 15.0, 600, TEXT), LevelText),
                            small_button("\u{25BC}", LevelButton(-1)),
                            small_button("\u{25B2}", LevelButton(1)),
                            separator(),
                            button("\u{1F3EA} Rooms", 14.5, RoomsButton),
                            button("\u{1F52C} Research", 14.5, ResearchButton),
                            button("\u{1F477} Staff", 14.5, StaffButton),
                            button("\u{1F4CA} Ledger", 14.5, LedgerButton),
                            button("\u{1F321} Overlay", 14.5, OverlayButton),
                            button("\u{1F4CB} Guide", 14.5, crate::guide::GuideHudButton),
                        ],
                    ),
                ],
            ),
        ],
    )
}

/// A small labelled value: a caption over a number.
fn chip(caption: &'static str, value: impl Bundle) -> impl Bundle {
    (
        column(0.0),
        Pickable::IGNORE,
        children![text_colored(caption, 11.5, 700, MUTED), value],
    )
}

/// The port's class, under the clock: a button that opens the port panel,
/// with how far along the next class is.
fn class_chip() -> impl Bundle {
    (
        bevy::ui_widgets::Button,
        bevy::picking::hover::Hovered::default(),
        Styled::default(),
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(10),
            padding: UiRect::axes(px(12), px(5)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(10)),
            ..default()
        },
        BackgroundColor(BUTTON),
        BorderColor::all(PANEL_EDGE),
        ClassChip,
        children![
            (
                Text::new("\u{2B50} --"),
                font(16.5, 800),
                TextColor(TEXT),
                ClassText,
                Pickable::IGNORE,
            ),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    (
                        Text::new(""),
                        font(12.5, 600),
                        TextColor(MUTED),
                        KeepColor,
                        ClassHint,
                        Pickable::IGNORE,
                    ),
                    bar(120.0, ACTIVE, ClassBar),
                ],
            ),
        ],
    )
}

fn panel_node() -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: px(10),
        padding: UiRect::axes(px(14), px(8)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(12)),
        ..default()
    }
}

fn separator() -> impl Bundle {
    (
        Node {
            width: px(1),
            height: px(30),
            margin: UiRect::horizontal(px(2)),
            ..default()
        },
        BackgroundColor(PANEL_EDGE),
        Pickable::IGNORE,
    )
}

pub(crate) fn on_hud_activate(
    activate: On<bevy::ui_widgets::Activate>,
    speeds: Query<&SpeedButton>,
    levels: Query<&LevelButton>,
    panel_buttons: Query<(
        Has<LedgerButton>,
        Has<StaffButton>,
        Has<RoomsButton>,
        Has<ResearchButton>,
        Has<ClassChip>,
    )>,
    overlay_buttons: Query<(), With<OverlayButton>>,
    view: Res<ViewLevel>,
    mut panels: crate::panels::Panels,
    mut overlay: ResMut<view::surface::TileOverlay>,
    mut set_speed: MessageWriter<SetSpeed>,
    mut focus: MessageWriter<FocusCamera>,
) {
    let entity = activate.entity;
    if let Ok(SpeedButton(speed)) = speeds.get(entity) {
        set_speed.write(SetSpeed(*speed));
    }
    if let Ok(LevelButton(step)) = levels.get(entity) {
        let level = (view.current as i16 + *step as i16).clamp(0, view.max as i16) as u8;
        focus.write(FocusCamera {
            level: Some(level),
            ..default()
        });
    }
    if let Ok((ledger, staff, rooms, research, port)) = panel_buttons.get(entity) {
        use crate::panels::PanelKind;
        for (pressed, kind) in [
            (ledger, PanelKind::Ledger),
            (staff, PanelKind::Staff),
            (rooms, PanelKind::Rooms),
            (research, PanelKind::Research),
            (port, PanelKind::Port),
        ] {
            if pressed {
                panels.toggle(kind);
            }
        }
    }
    if overlay_buttons.contains(entity) {
        toggle_overlay(&mut overlay);
    }
}

/// Turns the cleanliness overlay on or off.
pub fn toggle_overlay(overlay: &mut view::surface::TileOverlay) {
    overlay.channel = match overlay.channel {
        Some(_) => None,
        None => Some(view::surface::OverlayChannel::Cleanliness),
    };
}

/// Space toggles pause, resuming at normal speed.
pub(crate) fn pause_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    captured: Option<Res<camera::KeyboardCaptured>>,
    clock: Option<Res<GameClock>>,
    mut set_speed: MessageWriter<SetSpeed>,
) {
    if !keys.just_pressed(KeyCode::Space) || captured.is_some_and(|c| c.0) {
        return;
    }
    let Some(clock) = clock else {
        return;
    };
    set_speed.write(SetSpeed(if clock.speed == GameSpeed::Paused {
        GameSpeed::Normal
    } else {
        GameSpeed::Paused
    }));
}

/// O toggles the overlay.
pub(crate) fn overlay_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    captured: Option<Res<camera::KeyboardCaptured>>,
    mut overlay: ResMut<view::surface::TileOverlay>,
) {
    if keys.just_pressed(KeyCode::KeyO) && !captured.is_some_and(|c| c.0) {
        toggle_overlay(&mut overlay);
    }
}

/// A cleanliness rating below this is poor and shows as a warning.
pub const POOR_CLEANLINESS: u8 = 55;
/// Below this it shows as bad.
pub const BAD_CLEANLINESS: u8 = 35;

/// The cleanliness rating, the job count and the pests beside the money.
pub(crate) fn update_mess_readouts(
    cleanliness: Option<Res<protocol::grime::Cleanliness>>,
    summary: Option<Res<protocol::jobs::JobSummary>>,
    roster: Option<Res<protocol::peons::StaffRoster>>,
    pests: Option<Res<protocol::pests::PestReport>>,
    clock: Option<Res<GameClock>>,
    overlay: Res<view::surface::TileOverlay>,
    panels: crate::panels::PanelFlags,
    mut texts: ParamSet<(
        Query<(&mut Text, &mut TextColor), With<CleanText>>,
        Query<(&mut Text, &mut TextColor), With<JobsText>>,
        Query<(&mut Text, &mut TextColor), With<PestText>>,
    )>,
    mut pest_chips: Query<&mut Node, With<PestChip>>,
    mut buttons: Query<(
        &mut Styled,
        Has<OverlayButton>,
        Has<StaffButton>,
        Has<LedgerButton>,
        Has<RoomsButton>,
        Has<ResearchButton>,
        Has<ClassChip>,
    )>,
) {
    if let Some(clean) = &cleanliness {
        let line = format!("{}% {}", clean.rating, clean.label());
        let tone = if clean.rating < BAD_CLEANLINESS {
            BAD
        } else if clean.rating < POOR_CLEANLINESS {
            WARN
        } else {
            GOOD
        };
        let line = if clean.rating < POOR_CLEANLINESS {
            format!("\u{26A0} {line}")
        } else {
            line
        };
        for (mut text, mut color) in &mut texts.p0() {
            if text.0 != line {
                text.0 = line.clone();
            }
            color.set_if_neq(TextColor(tone));
        }
    }
    if let Some(summary) = &summary {
        let now = clock.as_ref().map_or(0, |c| c.tick);
        let default_roster = protocol::peons::StaffRoster::default();
        let roster = roster.as_deref().unwrap_or(&default_roster);
        let piling = !crate::staff::backlog(summary, roster, now).is_empty();
        let line = if piling {
            format!("\u{26A0} {} open", summary.open())
        } else {
            format!("{} open", summary.open())
        };
        for (mut text, mut color) in &mut texts.p1() {
            if text.0 != line {
                text.0 = line.clone();
            }
            color.set_if_neq(TextColor(if piling { WARN } else { TEXT }));
        }
    }
    let known = pests.as_ref().map_or(0, |p| p.discovered);
    for mut node in &mut pest_chips {
        let display = if known > 0 {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    if let Some(pests) = &pests {
        let line = format!(
            "\u{1F400} {} nest{} \u{00B7} {}",
            pests.discovered,
            if pests.discovered == 1 { "" } else { "s" },
            pests.known_population
        );
        let line = if pests.stock_eaten_today > 0 {
            format!("{line} \u{00B7} {} eaten", pests.stock_eaten_today)
        } else {
            line
        };
        for (mut text, _) in &mut texts.p2() {
            if text.0 != line {
                text.0 = line.clone();
            }
        }
    }
    for (mut style, is_overlay, is_staff, is_ledger, is_rooms, is_research, is_class) in
        &mut buttons
    {
        let active = if is_overlay {
            overlay.channel.is_some()
        } else if is_staff {
            panels.staff.open
        } else if is_ledger {
            panels.ledger.0
        } else if is_rooms {
            panels.rooms.open
        } else if is_research {
            panels.research.open
        } else if is_class {
            panels.port.open
        } else {
            continue;
        };
        if style.active != active {
            style.active = active;
        }
    }
}

/// The circling chip: how many ships are waiting for a pad.
pub(crate) fn update_traffic_chip(
    traffic: Option<Res<protocol::ships::Traffic>>,
    mut chips: Query<&mut Node, With<CirclingChip>>,
    mut texts: Query<&mut Text, With<CirclingText>>,
) {
    let Some(traffic) = traffic else { return };
    if !traffic.is_changed() {
        return;
    }
    let circling = traffic.circling;
    for mut node in &mut chips {
        let display = if circling > 0 {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    let line = format!("\u{2708} {circling} circling");
    for mut text in &mut texts {
        if text.0 != line {
            text.0 = line.clone();
        }
    }
}

pub(crate) fn update_clock(
    clock: Option<Res<GameClock>>,
    mut times: Query<&mut Text, (With<ClockText>, Without<DayText>)>,
    mut days: Query<&mut Text, (With<DayText>, Without<ClockText>)>,
    mut speeds: Query<(&SpeedButton, &mut Styled)>,
) {
    let Some(clock) = clock else { return };
    if !clock.is_changed() {
        return;
    }
    let time = format!("{:02}:{:02}", clock.hour(), clock.minute());
    for mut text in &mut times {
        if text.0 != time {
            text.0 = time.clone();
        }
    }
    let day = format!("\u{1F4C5} Day {}", clock.day());
    for mut text in &mut days {
        if text.0 != day {
            text.0 = day.clone();
        }
    }
    for (button, mut style) in &mut speeds {
        let active = clock.speed == button.0;
        if style.active != active {
            style.active = active;
        }
    }
}

pub(crate) fn update_players(
    mut commands: Commands,
    players: Query<(Entity, &Player)>,
    changed: Query<(), Changed<Player>>,
    mut removed: RemovedComponents<Player>,
    local: Res<LocalPlayer>,
    list: Single<Entity, With<PlayerList>>,
) {
    if changed.is_empty() && removed.read().count() == 0 && !local.is_changed() {
        return;
    }
    let mut players: Vec<_> = players.iter().collect();
    players.sort_by_key(|(_, player)| player.id);
    commands.entity(*list).despawn_related::<Children>();
    commands.entity(*list).with_children(|parent| {
        parent.spawn(text_colored(
            format!("\u{1F465} {}/{}", players.len(), MAX_PLAYERS),
            19.0,
            600,
            TEXT,
        ));
        for (entity, player) in players {
            let [r, g, b] = player.color;
            let is_local = local.entity == Some(entity);
            parent.spawn((
                Node {
                    padding: UiRect::axes(px(6), px(1)),
                    border: UiRect::all(px(if is_local { 2 } else { 0 })),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor(Color::srgb_u8(r, g, b)),
                BorderColor::all(Color::WHITE),
                Pickable::IGNORE,
                children![text_colored(
                    format!("P{}", player.id.0),
                    15.0,
                    800,
                    TEXT_DARK
                )],
            ));
        }
    });
}

pub(crate) fn update_level_text(
    view: Res<ViewLevel>,
    mut texts: Query<&mut Text, With<LevelText>>,
) {
    if !view.is_changed() {
        return;
    }
    for mut text in &mut texts {
        text.0 = format!("Level {}/{}", view.current, view.max);
    }
}

pub(crate) fn update_connection_text(
    state: Option<Res<State<ClientState>>>,
    mut texts: Query<&mut Text, With<ConnectionText>>,
) {
    let label = match state.as_deref().map(|s| s.get()) {
        Some(ClientState::Connecting) => "Connecting...",
        Some(ClientState::Disconnected) => "Disconnected",
        _ => "",
    };
    for mut text in &mut texts {
        if text.0 != label {
            text.0 = label.into();
        }
    }
}

/// `+1,234 cr` or `-56 cr`.
pub fn signed_whole(money: Money) -> String {
    if money.0 >= 0 {
        format!("+{}", money.whole())
    } else {
        money.whole()
    }
}

/// `+12.50` or `-3.00`.
pub fn signed_amount(money: Money) -> String {
    if money.0 >= 0 {
        format!("+{}", money.amount())
    } else {
        money.amount()
    }
}

/// Shows the balance, flashing green or red when it moves, with the size
/// of the change underneath for a moment.
pub(crate) fn update_wallet(
    time: Res<Time<Real>>,
    wallet: Option<Res<Wallet>>,
    ledger: Option<Res<Ledger>>,
    mut flash: ResMut<MoneyFlash>,
    mut balances: Query<
        (&mut Text, &mut TextColor),
        (
            With<BalanceText>,
            Without<BalanceDelta>,
            Without<ProfitText>,
        ),
    >,
    mut deltas: Query<
        (&mut Text, &mut TextColor),
        (
            With<BalanceDelta>,
            Without<BalanceText>,
            Without<ProfitText>,
        ),
    >,
    mut profits: Query<
        (&mut Text, &mut TextColor),
        (
            With<ProfitText>,
            Without<BalanceText>,
            Without<BalanceDelta>,
        ),
    >,
) {
    let now = time.elapsed_secs();
    if let Some(wallet) = &wallet {
        let balance = wallet.balance;
        match flash.last {
            Some(last) if last != balance => {
                let delta = balance - last;
                if now - flash.changed_at > FLASH_SECONDS * 0.6 {
                    flash.burst = Money::ZERO;
                }
                flash.burst += delta;
                flash.changed_at = now;
                flash.last = Some(balance);
            }
            None => flash.last = Some(balance),
            _ => {}
        }
        for (mut text, _) in &mut balances {
            let label = format!("\u{1F4B0} {}", balance);
            if text.0 != label {
                text.0 = label;
            }
        }
    }
    let age = now - flash.changed_at;
    let fresh = flash.burst != Money::ZERO && age < FLASH_SECONDS;
    let tone = if flash.burst.is_negative() { BAD } else { GOOD };
    // The balance itself flashes briefly, then settles back.
    let flash_amount = if fresh {
        (1.0 - age / 0.7).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let balance_color = mix(TEXT, tone, flash_amount);
    for (_, mut color) in &mut balances {
        color.set_if_neq(TextColor(balance_color));
    }
    for (mut text, mut color) in &mut deltas {
        let label = if fresh {
            signed_amount(flash.burst)
        } else {
            String::new()
        };
        if text.0 != label {
            text.0 = label;
        }
        let alpha = (1.0 - (age - FLASH_SECONDS * 0.5) / (FLASH_SECONDS * 0.5)).clamp(0.0, 1.0);
        color.set_if_neq(TextColor(tone.with_alpha(alpha)));
    }
    if let Some(ledger) = ledger
        && ledger.is_changed()
    {
        let profit = ledger.today.operating_profit();
        for (mut text, mut color) in &mut profits {
            text.0 = signed_whole(profit);
            color.0 = if profit.is_negative() { BAD } else { GOOD };
        }
    }
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let (a, b) = (a.to_linear(), b.to_linear());
    Color::from(a.mix(&b, t))
}

/// The class chip: the class's name, how many objectives toward the next
/// are met, and a bar of the average progress.
pub(crate) fn update_class_chip(
    data: Res<protocol::defs::GameData>,
    profile: Option<Res<protocol::profile::PortProfile>>,
    mut names: Query<&mut Text, (With<ClassText>, Without<ClassHint>)>,
    mut hints: Query<&mut Text, (With<ClassHint>, Without<ClassText>)>,
    mut bars: Query<&mut Node, With<ClassBar>>,
) {
    let Some(profile) = profile else { return };
    if !profile.is_changed() {
        return;
    }
    let defs = &data.profile;
    let name = format!("\u{2B50} {}", defs.class_name(profile.class));
    for mut text in &mut names {
        if text.0 != name {
            text.0 = name.clone();
        }
    }
    let (hint, fill) = match profile.next_class(defs) {
        Some(next) => {
            let (met, total) = profile.objectives_met();
            let fill = if profile.objectives.is_empty() {
                0.0
            } else {
                profile.objectives.iter().map(|o| o.fraction()).sum::<f32>()
                    / profile.objectives.len() as f32
            };
            (
                format!("Next: {} \u{00B7} {met}/{total}", defs.class_name(next)),
                fill,
            )
        }
        None => ("Top class".to_owned(), 1.0),
    };
    for mut text in &mut hints {
        if text.0 != hint {
            text.0 = hint.clone();
        }
    }
    for mut node in &mut bars {
        let width = percent(fill * 100.0);
        if node.width != width {
            node.width = width;
        }
    }
}
