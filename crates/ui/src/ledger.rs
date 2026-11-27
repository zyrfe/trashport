//! The ledger: sales per product (units, revenue, cost, profit, margin),
//! then landing fees, staff wages, restocking, building, hiring fees and
//! refunds, with totals.
//! Switchable between today, yesterday and all time. Opened from the HUD.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use protocol::defs::GameData;
use protocol::economy::{Ledger, LedgerPeriod, Money};

use crate::hud::signed_amount;
use crate::style::*;

/// Whether the ledger panel is open.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LedgerOpen(pub bool);

/// Which period the ledger shows.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LedgerPeriodChoice {
    #[default]
    Today,
    Yesterday,
    AllTime,
}

impl LedgerPeriodChoice {
    pub fn label(self) -> &'static str {
        match self {
            LedgerPeriodChoice::Today => "Today",
            LedgerPeriodChoice::Yesterday => "Yesterday",
            LedgerPeriodChoice::AllTime => "All time",
        }
    }

    pub fn period(self, ledger: &Ledger) -> &LedgerPeriod {
        match self {
            LedgerPeriodChoice::Today => &ledger.today,
            LedgerPeriodChoice::Yesterday => &ledger.yesterday,
            LedgerPeriodChoice::AllTime => &ledger.all_time,
        }
    }
}

#[derive(Component)]
pub(crate) struct LedgerPanel;
#[derive(Component)]
pub(crate) struct LedgerTable;
#[derive(Component)]
pub(crate) struct LedgerTitle;
#[derive(Component)]
pub(crate) struct PeriodButton(LedgerPeriodChoice);
#[derive(Component)]
pub(crate) struct CloseLedger;

pub(crate) fn ledger_panel() -> impl Bundle {
    (
        LedgerPanel,
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            top: px(152),
            width: px(720),
            max_height: percent(66),
            flex_direction: FlexDirection::Column,
            row_gap: px(10),
            padding: UiRect::all(px(18)),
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
                    (
                        text_colored("\u{1F4CA} Ledger", TITLE + 2.0, 800, TEXT),
                        LedgerTitle
                    ),
                    (
                        row(6.0),
                        Pickable::IGNORE,
                        children![
                            button("Today", 16.0, PeriodButton(LedgerPeriodChoice::Today)),
                            button(
                                "Yesterday",
                                16.0,
                                PeriodButton(LedgerPeriodChoice::Yesterday)
                            ),
                            button("All time", 16.0, PeriodButton(LedgerPeriodChoice::AllTime)),
                            small_button("\u{00D7}", CloseLedger),
                        ],
                    ),
                ],
            ),
            (
                Node {
                    display: Display::Grid,
                    grid_template_columns: vec![
                        GridTrack::fr(2.6),
                        GridTrack::fr(0.8),
                        GridTrack::fr(1.1),
                        GridTrack::fr(1.1),
                        GridTrack::fr(1.1),
                        GridTrack::fr(0.8),
                    ],
                    row_gap: px(6),
                    column_gap: px(8),
                    ..default()
                },
                LedgerTable,
                Pickable::IGNORE,
            ),
        ],
    )
}

pub(crate) fn on_ledger_activate(
    activate: On<Activate>,
    periods: Query<&PeriodButton>,
    closes: Query<(), With<CloseLedger>>,
    mut open: ResMut<LedgerOpen>,
    mut choice: ResMut<LedgerPeriodChoice>,
) {
    if let Ok(PeriodButton(period)) = periods.get(activate.entity) {
        *choice = *period;
    }
    if closes.contains(activate.entity) {
        open.0 = false;
    }
}

pub(crate) fn show_ledger(open: Res<LedgerOpen>, mut panels: Query<&mut Node, With<LedgerPanel>>) {
    if !open.is_changed() {
        return;
    }
    for mut node in &mut panels {
        node.display = if open.0 { Display::Flex } else { Display::None };
    }
}

fn margin_text(margin: Option<f64>) -> String {
    margin.map_or("-".into(), |m| format!("{:.0}%", m * 100.0))
}

fn tone(money: Money) -> Color {
    if money.is_negative() {
        BAD
    } else if money == Money::ZERO {
        MUTED
    } else {
        GOOD
    }
}

/// One row of the ledger table.
#[derive(Clone, Debug, PartialEq)]
pub enum LedgerRow {
    Header,
    /// One product: name, refusals, sold, revenue, cost, profit, margin.
    Good {
        name: String,
        refused: u32,
        sold: String,
        revenue: Money,
        cost: Money,
        profit: Money,
        margin: Option<f64>,
    },
    /// A line with one amount: label, note, amount, emphasised.
    Line {
        label: String,
        note: String,
        amount: Money,
        total: bool,
    },
    Empty,
}

/// The rows of the ledger table for one period.
pub fn ledger_rows(period: &LedgerPeriod, data: &GameData) -> Vec<LedgerRow> {
    let mut rows = vec![LedgerRow::Header];
    if period.goods.is_empty() {
        rows.push(LedgerRow::Empty);
    }
    for totals in &period.goods {
        let (name, unit) = data
            .good(&totals.good)
            .map_or((totals.good.clone(), String::new()), |good| {
                (good.name.clone(), good.unit.clone())
            });
        let sold = if unit == "litre" {
            format!("{} L", totals.units_sold)
        } else {
            totals.units_sold.to_string()
        };
        rows.push(LedgerRow::Good {
            name,
            refused: totals.refused,
            sold,
            revenue: totals.revenue,
            cost: totals.cost,
            profit: totals.gross_profit(),
            margin: totals.margin(),
        });
    }
    let revenue = period.revenue();
    let cost = period.cost_of_goods();
    rows.push(LedgerRow::Good {
        name: "Sales total".into(),
        refused: 0,
        // Litres and cans do not add up; leave the total count out.
        sold: String::new(),
        revenue,
        cost,
        profit: revenue - cost,
        margin: (revenue.0 != 0).then(|| (revenue - cost).0 as f64 / revenue.0 as f64),
    });
    let line = |label: &str, note: &str, amount: Money, total: bool| LedgerRow::Line {
        label: label.into(),
        note: note.into(),
        amount,
        total,
    };
    rows.push(line("Landing fees", "", period.landing_fees, false));
    rows.push(line("Staff wages", "paid at each day's end", -period.wages, false));
    rows.push(line(
        "Operating profit",
        "sales profit + landing fees - wages",
        period.operating_profit(),
        true,
    ));
    rows.push(line(
        "Restocking",
        "goods bought at wholesale",
        -period.restock,
        false,
    ));
    rows.push(line("Building", "", -period.building, false));
    rows.push(line("Hiring fees", "", -period.hiring, false));
    rows.push(line("Bulldozing refunds", "", period.refunds, false));
    rows.push(line(
        "Net cash flow",
        "everything in and out of the wallet",
        period.net_cash(),
        true,
    ));
    rows
}

fn cell(
    value: String,
    color: Color,
    weight: u16,
    right: bool,
    span: u16,
    rule: bool,
) -> impl Bundle {
    (
        Node {
            justify_content: if right {
                JustifyContent::FlexEnd
            } else {
                JustifyContent::FlexStart
            },
            align_items: AlignItems::Baseline,
            column_gap: px(8),
            grid_column: GridPlacement::span(span),
            padding: UiRect::vertical(px(if rule { 5 } else { 1 })),
            border: UiRect::top(px(if rule { 1 } else { 0 })),
            ..default()
        },
        BorderColor::all(PANEL_EDGE),
        Pickable::IGNORE,
        children![text_colored(value, BODY, weight, color)],
    )
}

/// Refills the table when the ledger or the chosen period changes.
pub(crate) fn update_ledger(
    mut commands: Commands,
    open: Res<LedgerOpen>,
    ledger: Option<Res<Ledger>>,
    data: Res<GameData>,
    choice: Res<LedgerPeriodChoice>,
    table: Query<Entity, With<LedgerTable>>,
    mut titles: Query<&mut Text, With<LedgerTitle>>,
    mut periods: Query<(&PeriodButton, &mut Styled)>,
    mut shown: Local<Option<(LedgerPeriodChoice, u64)>>,
    mut refreshed: Local<f32>,
    time: Res<Time<Real>>,
) {
    for (button, mut style) in &mut periods {
        let active = button.0 == *choice;
        if style.active != active {
            style.active = active;
        }
    }
    if !open.0 {
        *shown = None;
        return;
    }
    let Some(ledger) = ledger else { return };
    let Ok(table) = table.single() else { return };
    // Rebuild on change, at most a few times a second.
    let now = time.elapsed_secs();
    let stale = shown.is_none_or(|(period, day)| period != *choice || day != ledger.day)
        || (ledger.is_changed() && now - *refreshed > 0.25);
    if !stale && shown.is_some() {
        return;
    }
    *shown = Some((*choice, ledger.day));
    *refreshed = now;
    for mut title in &mut titles {
        title.0 = match *choice {
            LedgerPeriodChoice::Today => format!("\u{1F4CA} Ledger \u{00B7} Day {}", ledger.day),
            LedgerPeriodChoice::Yesterday => format!(
                "\u{1F4CA} Ledger \u{00B7} Day {}",
                ledger.day.saturating_sub(1).max(1)
            ),
            LedgerPeriodChoice::AllTime => "\u{1F4CA} Ledger \u{00B7} All time".to_owned(),
        };
    }
    commands.entity(table).despawn_related::<Children>();
    let rows = ledger_rows(choice.period(&ledger), &data);
    commands.entity(table).with_children(|parent| {
        for row in rows {
            match row {
                LedgerRow::Header => {
                    for (i, title) in ["Product", "Sold", "Revenue", "Cost", "Profit", "Margin"]
                        .into_iter()
                        .enumerate()
                    {
                        parent.spawn(cell(title.into(), MUTED, 700, i > 0, 1, false));
                    }
                }
                LedgerRow::Empty => {
                    parent.spawn(cell("No sales yet".into(), FAINT, 500, false, 6, false));
                }
                LedgerRow::Good {
                    name,
                    refused,
                    sold,
                    revenue,
                    cost,
                    profit,
                    margin,
                } => {
                    let total = name == "Sales total";
                    let weight = if total { 800 } else { 500 };
                    parent
                        .spawn(cell(name, TEXT, weight, false, 1, total))
                        .with_children(|name_cell| {
                            if refused > 0 {
                                name_cell.spawn(text_colored(
                                    format!("{refused} refused"),
                                    SMALL - 1.0,
                                    600,
                                    WARN,
                                ));
                            }
                        });
                    parent.spawn(cell(sold, TEXT, weight, true, 1, total));
                    parent.spawn(cell(revenue.amount(), TEXT, weight, true, 1, total));
                    parent.spawn(cell(
                        format!("-{}", cost.amount()),
                        MUTED,
                        weight,
                        true,
                        1,
                        total,
                    ));
                    parent.spawn(cell(
                        signed_amount(profit),
                        tone(profit),
                        weight,
                        true,
                        1,
                        total,
                    ));
                    parent.spawn(cell(margin_text(margin), TEXT, weight, true, 1, total));
                }
                LedgerRow::Line {
                    label,
                    note,
                    amount,
                    total,
                } => {
                    let weight = if total { 800 } else { 500 };
                    parent
                        .spawn(cell(label, TEXT, weight, false, 4, total))
                        .with_children(|label_cell| {
                            if !note.is_empty() {
                                label_cell.spawn(text_colored(note, SMALL - 1.0, 500, FAINT));
                            }
                        });
                    parent.spawn(cell(
                        signed_amount(amount),
                        tone(amount),
                        weight,
                        true,
                        1,
                        total,
                    ));
                    parent.spawn(cell(String::new(), TEXT, weight, true, 1, total));
                }
            }
        }
    });
}
