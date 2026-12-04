//! The staff panel, opened from the HUD: hire a janitor, technician, clerk
//! or cook (fee and daily wage shown, greyed out when the wallet cannot
//! cover the fee; a Hire card closes the panel and puts the new hire on the
//! cursor to be set down in the world, see `buildtools::carry`), the roster
//! with each member's role, name, state, job and room, a fire button that
//! asks inline before sending, the total daily
//! wages, and the job board at a glance with a warning when work piles up.
//!
//! The layout is built once; roster rows are rebuilt only when someone joins
//! or leaves or a confirmation opens, and every text is refreshed in place,
//! so buttons keep their hover state while the roster ticks over.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use protocol::clock::{GameClock, TICKS_PER_DAY};
use protocol::defs::GameData;
use protocol::economy::Wallet;
use protocol::jobs::{JobKind, JobSummary, StaffRole};
use protocol::peons::{StaffCommand, StaffId, StaffMember, StaffRoster, StaffState};

use crate::style::*;

/// Whether the staff panel is open, and which firing is being confirmed.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StaffPanelState {
    pub open: bool,
    /// The staff member whose "Fire" was pressed, awaiting "Yes".
    pub confirm_fire: Option<StaffId>,
}

#[derive(Component)]
pub(crate) struct StaffPanel;
#[derive(Component)]
pub(crate) struct RosterList;
#[derive(Component)]
pub(crate) struct CloseStaff;
/// Hire one of a role.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HireButton(pub StaffRole);
/// Asks to fire one staff member.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireButton(pub StaffId);
/// Confirms firing.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireYes(pub StaffId);
/// Cancels firing.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireNo;
/// Picks up the selected staff member, to set them down somewhere else.
/// Shown in the inspector for staff.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickUpButton;

/// A text in the staff panel refreshed every frame.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) enum StaffText {
    HireCost(StaffRole),
    Count,
    Wages,
    RosterState(StaffId),
    RosterWage(StaffId),
    JobOpen(JobKind),
    JobBlocked(JobKind),
    JobClaimed(JobKind),
    JobWait(JobKind),
    JobWarning,
}

/// Role icons, used on the roster, the badges over staff and the HUD.
pub fn role_icon(role: StaffRole) -> &'static str {
    match role {
        StaffRole::Janitor => "\u{1F9F9}",    // broom
        StaffRole::Technician => "\u{1F527}", // wrench
        StaffRole::Clerk => "\u{1F6CE}",      // bellhop bell
        StaffRole::Cook => "\u{1F373}",       // frying pan
        StaffRole::Researcher => "\u{1F52C}", // microscope
    }
}

/// Game time in ticks as `3 min` or `1.5 h`.
pub fn wait_text(ticks: u64) -> String {
    let minutes = ticks as f64 * 24.0 * 60.0 / TICKS_PER_DAY as f64;
    if minutes >= 90.0 {
        format!("{:.1} h", minutes / 60.0)
    } else {
        format!("{:.0} min", minutes.max(1.0))
    }
}

/// Open jobs per worker above which work is piling up whatever the wait.
pub const BACKLOG_PER_WORKER: usize = 15;
/// Open jobs per worker above which a long wait means work is piling up.
pub const SLOW_PER_WORKER: usize = 8;
/// How long the oldest job must have waited for [`SLOW_PER_WORKER`] to
/// count: two game hours.
pub const SLOW_WAIT_TICKS: u64 = TICKS_PER_DAY / 12;
/// Open jobs with nobody of the role at all that are worth a warning.
pub const UNSTAFFED_JOBS: u32 = 3;

/// Open jobs of one kind are piling up: a few with nobody to do them, very
/// many per worker, or many per worker with the oldest waiting long. One
/// old job among a handful is not a backlog: a worker gets there. Jobs no
/// worker can reach are left out.
pub fn kind_backlogged(summary: &JobSummary, kind: JobKind, staff: usize, now: u64) -> bool {
    let counts = summary.kind(kind);
    let open = counts.open.saturating_sub(counts.unreachable);
    if open == 0 {
        return false;
    }
    if staff == 0 {
        return open >= UNSTAFFED_JOBS;
    }
    let per_worker = open as usize / staff.max(1);
    let waited = counts
        .oldest_since
        .is_some_and(|since| now.saturating_sub(since) > SLOW_WAIT_TICKS);
    per_worker > BACKLOG_PER_WORKER || (per_worker > SLOW_PER_WORKER && waited)
}

/// Whether there is work for this role, but every open job is out of reach.
fn waiting_for_access(summary: &JobSummary, role: StaffRole) -> bool {
    let mut blocked = false;
    for kind in JobKind::ALL.into_iter().filter(|kind| kind.role() == role) {
        let counts = summary.kind(kind);
        if counts.open > counts.unreachable {
            return false;
        }
        blocked |= counts.unreachable > 0;
    }
    blocked
}

/// Which roles are short of hands, for the warning line.
pub fn backlog(summary: &JobSummary, roster: &StaffRoster, now: u64) -> Vec<StaffRole> {
    let mut roles = Vec::new();
    for kind in JobKind::ALL {
        let role = kind.role();
        let staff = roster
            .staff
            .iter()
            .filter(|s| s.role == role && s.state != StaffState::Leaving)
            .count();
        if kind_backlogged(summary, kind, staff, now) && !roles.contains(&role) {
            roles.push(role);
        }
    }
    roles
}

fn field(text: StaffText, size: f32, weight: u16, color: Color) -> impl Bundle {
    (
        Text::new(""),
        font(size, weight),
        TextColor(color),
        crate::inspector::FieldBase(color),
        text,
        Pickable::IGNORE,
    )
}

fn hire_card(role: StaffRole) -> impl Bundle {
    (
        bevy::ui_widgets::Button,
        bevy::picking::hover::Hovered::default(),
        Styled::default(),
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            row_gap: px(2),
            padding: UiRect::axes(px(12), px(7)),
            border_radius: BorderRadius::all(px(10)),
            flex_grow: 1.0,
            ..default()
        },
        BackgroundColor(BUTTON),
        HireButton(role),
        children![
            (
                Text::new(format!("{} Hire {}", role_icon(role), role.label())),
                font(17.0, 800),
                TextColor(TEXT),
                Pickable::IGNORE,
            ),
            (field(StaffText::HireCost(role), 14.0, 600, MUTED), KeepColor),
        ],
    )
}

pub(crate) fn staff_panel() -> impl Bundle {
    let job_cell = |text: StaffText, right: bool| {
        (
            Node {
                justify_content: if right {
                    JustifyContent::FlexEnd
                } else {
                    JustifyContent::FlexStart
                },
                ..default()
            },
            Pickable::IGNORE,
            children![field(text, BODY, 700, TEXT)],
        )
    };
    let job_row = |kind: JobKind| {
        (
            Node {
                display: Display::Grid,
                grid_template_columns: vec![
                    GridTrack::fr(2.0),
                    GridTrack::fr(1.0),
                    GridTrack::fr(1.0),
                    GridTrack::fr(1.0),
                    GridTrack::fr(1.4),
                ],
                column_gap: px(8),
                ..default()
            },
            Pickable::IGNORE,
            children![
                (
                    Node::default(),
                    Pickable::IGNORE,
                    children![text_colored(kind.label(), BODY, 600, TEXT)],
                ),
                job_cell(StaffText::JobOpen(kind), true),
                job_cell(StaffText::JobBlocked(kind), true),
                job_cell(StaffText::JobClaimed(kind), true),
                job_cell(StaffText::JobWait(kind), true),
            ],
        )
    };
    (
        StaffPanel,
        Node {
            position_type: PositionType::Absolute,
            right: px(12),
            top: px(152),
            width: px(560),
            max_height: percent(66),
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            padding: UiRect::all(px(16)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(14)),
            overflow: Overflow::scroll_y(),
            display: Display::None,
            ..default()
        },
        BackgroundColor(PANEL_SOLID),
        BorderColor::all(PANEL_EDGE),
        GlobalZIndex(5),
        children![
            (
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    text_colored("\u{1F477} Staff", TITLE + 2.0, 800, TEXT),
                    small_button("\u{00D7}", CloseStaff),
                ],
            ),
            (
                row(8.0),
                Pickable::IGNORE,
                children![hire_card(StaffRole::Janitor), hire_card(StaffRole::Technician)],
            ),
            (
                row(8.0),
                Pickable::IGNORE,
                children![hire_card(StaffRole::Clerk), hire_card(StaffRole::Cook)],
            ),
            (
                row(8.0),
                Pickable::IGNORE,
                children![hire_card(StaffRole::Researcher)],
            ),
            divider(),
            (
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Baseline,
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    field(StaffText::Count, BODY + 1.0, 800, TEXT),
                    field(StaffText::Wages, BODY, 700, WARN),
                ],
            ),
            (column(4.0), RosterList, Pickable::IGNORE),
            divider(),
            text_colored("Job board", BODY + 1.0, 800, TEXT),
            (
                Node {
                    display: Display::Grid,
                    grid_template_columns: vec![
                        GridTrack::fr(2.0),
                        GridTrack::fr(1.0),
                        GridTrack::fr(1.0),
                        GridTrack::fr(1.0),
                        GridTrack::fr(1.4),
                    ],
                    column_gap: px(8),
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    text_colored("Work", SMALL, 700, MUTED),
                    (
                        Node {
                            justify_content: JustifyContent::FlexEnd,
                            ..default()
                        },
                        Pickable::IGNORE,
                        children![text_colored("Ready", SMALL, 700, MUTED)],
                    ),
                    (
                        Node {
                            justify_content: JustifyContent::FlexEnd,
                            ..default()
                        },
                        Pickable::IGNORE,
                        children![text_colored("Blocked", SMALL, 700, MUTED)],
                    ),
                    (
                        Node {
                            justify_content: JustifyContent::FlexEnd,
                            ..default()
                        },
                        Pickable::IGNORE,
                        children![text_colored("Doing", SMALL, 700, MUTED)],
                    ),
                    (
                        Node {
                            justify_content: JustifyContent::FlexEnd,
                            ..default()
                        },
                        Pickable::IGNORE,
                        children![text_colored("Oldest wait", SMALL, 700, MUTED)],
                    ),
                ],
            ),
            job_row(JobKind::CleanTile),
            job_row(JobKind::EmptyBin),
            job_row(JobKind::Repair),
            job_row(JobKind::ClearNest),
            job_row(JobKind::Build),
            field(StaffText::JobWarning, SMALL + 0.5, 700, MUTED),
        ],
    )
}

pub(crate) fn on_staff_activate(
    activate: On<Activate>,
    hires: Query<(&HireButton, &Styled)>,
    fires: Query<&FireButton>,
    yes: Query<&FireYes>,
    no: Query<(), With<FireNo>>,
    closes: Query<(), With<CloseStaff>>,
    pick_ups: Query<(), With<PickUpButton>>,
    selection: Option<Res<buildtools::Selection>>,
    members: Query<&StaffMember>,
    mut carry: Option<ResMut<buildtools::Carry>>,
    mut state: ResMut<StaffPanelState>,
    mut send: MessageWriter<StaffCommand>,
) {
    let entity = activate.entity;
    if let Ok((HireButton(role), style)) = hires.get(entity)
        && !style.disabled
    {
        // The new hire goes on the cursor, and the panel out of the way so
        // the world can be clicked. The fee is paid when they are set down.
        if let Some(carry) = carry.as_deref_mut() {
            carry.hire(*role);
        }
        state.open = false;
        state.confirm_fire = None;
    }
    if pick_ups.contains(entity)
        && let Some(peon) = selection.and_then(|s| s.entity)
        && let Ok(member) = members.get(peon)
        && member.state != StaffState::Leaving
        && let Some(carry) = carry.as_deref_mut()
    {
        carry.pick_up(peon, member.id, false);
    }
    if let Ok(FireButton(id)) = fires.get(entity) {
        state.confirm_fire = Some(*id);
    }
    if let Ok(FireYes(id)) = yes.get(entity) {
        send.write(StaffCommand::Fire { staff: *id });
        state.confirm_fire = None;
    }
    if no.contains(entity) {
        state.confirm_fire = None;
    }
    if closes.contains(entity) {
        state.open = false;
        state.confirm_fire = None;
    }
}

pub(crate) fn show_staff_panel(
    state: Res<StaffPanelState>,
    mut panels: Query<&mut Node, With<StaffPanel>>,
) {
    if !state.is_changed() {
        return;
    }
    for mut node in &mut panels {
        let display = if state.open {
            Display::Flex
        } else {
            Display::None
        };
        node.display = display;
    }
}

/// Rebuilds the roster rows when someone joins or leaves, or a firing is
/// being confirmed.
pub(crate) fn rebuild_roster(
    mut commands: Commands,
    state: Res<StaffPanelState>,
    roster: Option<Res<StaffRoster>>,
    list: Query<Entity, With<RosterList>>,
    mut shown: Local<Option<(Vec<(StaffId, String)>, Option<StaffId>)>>,
) {
    let Ok(list) = list.single() else { return };
    let members: Vec<(StaffId, String)> = roster
        .as_ref()
        .map(|r| r.staff.iter().map(|s| (s.id, s.name.clone())).collect())
        .unwrap_or_default();
    let key = (members, state.confirm_fire);
    if shown.as_ref() == Some(&key) {
        return;
    }
    *shown = Some(key);
    commands.entity(list).despawn_related::<Children>();
    let Some(roster) = roster else { return };
    commands.entity(list).with_children(|parent| {
        if roster.staff.is_empty() {
            parent.spawn(text_colored(
                "Nobody yet. Janitors keep the floors clean; technicians fix what breaks; clerks and cooks run the bays.",
                SMALL,
                500,
                FAINT,
            ));
        }
        for member in &roster.staff {
            let confirming = state.confirm_fire == Some(member.id);
            parent
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(4),
                        padding: UiRect::axes(px(10), px(6)),
                        border_radius: BorderRadius::all(px(9)),
                        ..default()
                    },
                    BackgroundColor(INSET),
                    Pickable::IGNORE,
                ))
                .with_children(|card| {
                    card.spawn((
                        Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            column_gap: px(8),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|line| {
                        line.spawn((
                            column(1.0),
                            Pickable::IGNORE,
                            children![
                                text_colored(
                                    format!(
                                        "{} {}  \u{00B7}  {}",
                                        role_icon(member.role),
                                        member.name,
                                        member.role.label()
                                    ),
                                    BODY,
                                    800,
                                    TEXT,
                                ),
                                field(StaffText::RosterState(member.id), SMALL, 600, MUTED),
                            ],
                        ));
                        line.spawn((
                            row(8.0),
                            Pickable::IGNORE,
                            children![
                                field(StaffText::RosterWage(member.id), SMALL, 700, MUTED),
                                button("Fire", 14.0, FireButton(member.id)),
                            ],
                        ));
                    });
                    if confirming {
                        card.spawn((
                            Node {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: px(8),
                                padding: UiRect::all(px(6)),
                                border_radius: BorderRadius::all(px(8)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.6, 0.12, 0.08, 0.5)),
                            Pickable::IGNORE,
                            children![
                                text_colored(
                                    format!("Let {} go?", member.name),
                                    15.0,
                                    700,
                                    TEXT
                                ),
                                button("Yes, fire", 14.0, FireYes(member.id)),
                                button("Keep", 14.0, FireNo),
                            ],
                        ));
                    }
                });
        }
    });
}

/// Refreshes every text and the hire buttons from the replicated data.
pub(crate) fn refresh_staff_panel(
    state: Res<StaffPanelState>,
    data: Res<GameData>,
    wallet: Option<Res<Wallet>>,
    roster: Option<Res<StaffRoster>>,
    summary: Option<Res<JobSummary>>,
    clock: Option<Res<GameClock>>,
    rooms: Query<&protocol::rooms::Room>,
    mut texts: Query<(
        &StaffText,
        &crate::inspector::FieldBase,
        &mut Text,
        &mut TextColor,
    )>,
    mut hires: Query<(&HireButton, &mut Styled)>,
) {
    if !state.open {
        return;
    }
    let balance = wallet.map(|w| w.balance);
    for (HireButton(role), mut style) in &mut hires {
        let affordable = match (data.staff(*role), balance) {
            (Some(def), Some(balance)) => balance >= def.hire_fee,
            (Some(_), None) => true,
            (None, _) => false,
        };
        let next = Styled {
            active: false,
            disabled: !affordable,
        };
        if *style != next {
            *style = next;
        }
    }
    let now = clock.as_ref().map_or(0, |c| c.tick);
    let default_roster = StaffRoster::default();
    let roster = roster.as_deref().unwrap_or(&default_roster);
    let default_summary = JobSummary::default();
    let summary = summary.as_deref().unwrap_or(&default_summary);
    let short = backlog(summary, roster, now);
    for (text, base, mut value, mut color) in &mut texts {
        let mut tone = None;
        let line = match *text {
            StaffText::HireCost(role) => match data.staff(role) {
                Some(def) => {
                    if balance.is_some_and(|b| b < def.hire_fee) {
                        tone = Some(BAD);
                    }
                    format!(
                        "Fee {}  \u{00B7}  {} a day",
                        def.hire_fee.whole(),
                        def.wage.whole()
                    )
                }
                None => "Not for hire".into(),
            },
            StaffText::Count => format!("On the payroll ({})", roster.staff.len()),
            StaffText::Wages => {
                let total = roster
                    .staff
                    .iter()
                    .map(|s| s.wage)
                    .fold(protocol::economy::Money::ZERO, |a, b| a + b);
                if roster.unpaid {
                    tone = Some(BAD);
                    format!("Wages {} a day \u{00B7} UNPAID", total.whole())
                } else {
                    format!("Wages {} a day", total.whole())
                }
            }
            StaffText::RosterState(id) => match roster.get(id) {
                Some(member) => {
                    tone = Some(match member.state {
                        StaffState::Working => GOOD,
                        StaffState::Unpaid | StaffState::Leaving => BAD,
                        StaffState::OnBreak => WARN,
                        _ => MUTED,
                    });
                    let state = match member.job {
                        Some(job) => format!("{} \u{00B7} {}", member.state.label(), job.label()),
                        None if member.state == StaffState::Idle
                            && waiting_for_access(summary, member.role) => "Waiting for access".to_owned(),
                        None => member.state.label().to_owned(),
                    };
                    if member.role.takes_jobs() {
                        state
                    } else {
                        let room = member
                            .room
                            .and_then(|id| rooms.iter().find(|r| r.id == id))
                            .map_or("no room yet".to_owned(), |r| r.name.clone());
                        format!("{state} \u{00B7} {room}")
                    }
                }
                None => String::new(),
            },
            StaffText::RosterWage(id) => roster
                .get(id)
                .map_or(String::new(), |m| format!("{} / day", m.wage.whole())),
            StaffText::JobOpen(kind) => {
                let counts = summary.kind(kind);
                let open = counts.open.saturating_sub(counts.unreachable);
                let staff = roster.count(kind.role());
                if kind_backlogged(summary, kind, staff, now) {
                    tone = Some(WARN);
                }
                open.to_string()
            }
            StaffText::JobBlocked(kind) => summary.kind(kind).unreachable.to_string(),
            StaffText::JobClaimed(kind) => summary.kind(kind).claimed.to_string(),
            StaffText::JobWait(kind) => match summary.kind(kind).oldest_since {
                Some(since) if summary.kind(kind).open > 0 => wait_text(now.saturating_sub(since)),
                _ => "-".into(),
            },
            StaffText::JobWarning => {
                if short.is_empty() && summary.kinds.iter().any(|counts| counts.unreachable > 0) {
                    tone = Some(WARN);
                    "Some jobs are waiting for a clear route.".into()
                } else if short.is_empty() {
                    tone = Some(GOOD);
                    "\u{2714} Keeping up with the work.".into()
                } else {
                    tone = Some(WARN);
                    let names: Vec<String> = short
                        .iter()
                        .map(|role| format!("{}s", role.label().to_lowercase()))
                        .collect();
                    format!(
                        "\u{26A0} Work is piling up. Hire more {}.",
                        names.join(" and ")
                    )
                }
            }
        };
        if value.0 != line {
            value.0 = line;
        }
        color.set_if_neq(TextColor(tone.unwrap_or(base.0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::jobs::JobKindSummary;

    fn summary(open: u32, unreachable: u32, oldest_since: u64) -> JobSummary {
        let mut summary = JobSummary::default();
        summary.kinds[JobKind::CleanTile.index()] = JobKindSummary {
            open,
            claimed: 0,
            unreachable,
            oldest_since: Some(oldest_since),
        };
        summary
    }

    #[test]
    fn backlog_flags_kinds_with_no_one_to_do_them() {
        let three = summary(3, 0, 100);
        assert!(kind_backlogged(&three, JobKind::CleanTile, 0, 120));
        assert!(!kind_backlogged(&three, JobKind::CleanTile, 1, 120));
        assert!(!kind_backlogged(&three, JobKind::Repair, 0, 120));
        // A couple of jobs with nobody to do them is not worth a warning yet.
        assert!(!kind_backlogged(&summary(2, 0, 100), JobKind::CleanTile, 0, 120));
        assert_eq!(wait_text(150), "60 min");
        assert_eq!(wait_text(600), "4.0 h");
    }

    #[test]
    fn one_old_job_among_a_few_is_not_a_backlog() {
        let hours_later = 100 + TICKS_PER_DAY / 4;
        // Six open, one waiting hours, one janitor: the last pass's false alarm.
        assert!(!kind_backlogged(&summary(6, 0, 100), JobKind::CleanTile, 1, hours_later));
        // Many per worker and a long wait: piling up.
        assert!(kind_backlogged(&summary(10, 0, 100), JobKind::CleanTile, 1, hours_later));
        // The same with a fresh queue is a busy moment, not a backlog.
        assert!(!kind_backlogged(&summary(10, 0, 100), JobKind::CleanTile, 1, 120));
        // Very many per worker is piling up however fresh.
        assert!(kind_backlogged(&summary(40, 0, 100), JobKind::CleanTile, 2, 120));
        // Jobs nobody can reach do not count.
        assert!(!kind_backlogged(&summary(40, 30, 100), JobKind::CleanTile, 2, hours_later));
    }
}
