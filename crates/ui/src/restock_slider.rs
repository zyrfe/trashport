//! The restock slider above a stock slot's "Restock now" button: how much
//! to order. The track is the whole slot, from empty to full. What is on the
//! shelf or in the tank, and already on order, fills it from the left, the
//! thumb marks the level after this order, and the part of the track the
//! wallet cannot pay for is tinted, so the thumb stops where the money runs
//! out.
//!
//! Until the player drags it, the slider sits at the most they can order:
//! the room left, or what the wallet covers if that is less. It follows the
//! wallet and the slot as they change; a dragged amount is kept until the
//! order is sent.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::ui_widgets::{
    Slider, SliderOrientation, SliderPrecision, SliderRange, SliderStep, SliderThumb,
    SliderValue, TrackClick, ValueChange,
};
use buildtools::Selection;
use protocol::defs::GameData;
use protocol::economy::{Money, Stock, StockSlot, Wallet, affordable_units};
use protocol::research::Modifiers;

use crate::style::*;

/// Thumb width in logical pixels.
const THUMB: f32 = 14.0;
const HEIGHT: f32 = 24.0;
const RAIL: f32 = 8.0;

/// The slider for one stock slot of the selected object. Its value is the
/// slot's level after the order, in units.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct RestockSlider(pub usize);

/// The slider's thumb.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct RestockThumb(pub usize);

/// One coloured stretch of the rail.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct RestockBand(pub usize, pub Band);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    /// On hand and on order.
    Have,
    /// This order.
    Order,
    /// Room the wallet cannot pay for.
    Unaffordable,
}

/// The line under the slider: how much, and what it costs.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct RestockLabel(pub usize);

/// Amounts the player dragged to, by object and slot. A slot not here
/// orders the most it can.
#[derive(Resource, Default, Debug)]
pub struct RestockAmounts(pub HashMap<(Entity, usize), u32>);

/// What a slot can order right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestockRoom {
    /// On hand plus on order.
    pub have: u32,
    pub capacity: u32,
    /// The room left in the slot.
    pub room: u32,
    /// The most the wallet pays for, at most `room`.
    pub max: u32,
}

impl RestockRoom {
    pub fn of(slot: &StockSlot, unit_cost: Money, balance: Money) -> Self {
        let have = (slot.units + slot.incoming).min(slot.capacity);
        let room = if slot.next_good.is_some() { 0 } else { slot.shortfall() };
        Self {
            have,
            capacity: slot.capacity,
            room,
            max: room.min(affordable_units(balance, unit_cost)),
        }
    }

    /// The amount to order: what was dragged to, or the most there is,
    /// never more than the most.
    pub fn chosen(&self, dragged: Option<u32>) -> u32 {
        dragged.unwrap_or(self.max).min(self.max)
    }
}

/// The slot, its unit cost and the wallet's balance, for a slot of the
/// selected object.
fn slot_room(
    index: usize,
    selection: &Selection,
    stocks: &Query<&Stock>,
    data: &GameData,
    wallet: Option<&Wallet>,
    modifiers: Option<&Modifiers>,
) -> Option<(Entity, RestockRoom, Money)> {
    let entity = selection.entity?;
    let slot = stocks.get(entity).ok()?.slots.get(index)?;
    let cost = data.good(&slot.good)?.order_cost(modifiers);
    let balance = wallet.map_or(Money::ZERO, |w| w.balance);
    Some((entity, RestockRoom::of(slot, cost, balance), cost))
}

/// The amount the selected object's slot `index` would order now, if any.
pub fn chosen_units(
    index: usize,
    selection: &Selection,
    stocks: &Query<&Stock>,
    data: &GameData,
    wallet: Option<&Wallet>,
    modifiers: Option<&Modifiers>,
    amounts: &RestockAmounts,
) -> Option<(Entity, RestockRoom, u32)> {
    let (entity, room, _) = slot_room(index, selection, stocks, data, wallet, modifiers)?;
    let dragged = amounts.0.get(&(entity, index)).copied();
    Some((entity, room, room.chosen(dragged)))
}

fn band(index: usize, which: Band, color: Color) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: percent(0),
            width: percent(0),
            height: percent(100),
            ..default()
        },
        BackgroundColor(color),
        RestockBand(index, which),
        Pickable::IGNORE,
    )
}

/// The slider and its label, `width` logical pixels wide.
pub fn restock_slider(index: usize, width: f32) -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                Node {
                    width: px(width),
                    height: px(HEIGHT),
                    ..default()
                },
                Slider {
                    track_click: TrackClick::Snap,
                    orientation: SliderOrientation::Horizontal,
                },
                SliderValue(0.0),
                SliderRange::new(0.0, 1.0),
                SliderStep(1.0),
                SliderPrecision(0),
                RestockSlider(index),
                children![
                    // The rail, inset by half a thumb at each end so a
                    // band's edge lines up with the thumb's centre.
                    (
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(THUMB / 2.0),
                            right: px(THUMB / 2.0),
                            top: px((HEIGHT - RAIL) / 2.0),
                            height: px(RAIL),
                            border_radius: BorderRadius::all(px(RAIL / 2.0)),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        BackgroundColor(BAR_BACK),
                        Pickable::IGNORE,
                        children![
                            band(index, Band::Have, MUTED.with_alpha(0.6)),
                            band(index, Band::Order, GOOD),
                            band(index, Band::Unaffordable, BAD.with_alpha(0.35)),
                        ],
                    ),
                    // The thumb travels the width less its own.
                    (
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(0),
                            right: px(THUMB),
                            top: px(0),
                            bottom: px(0),
                            ..default()
                        },
                        Pickable::IGNORE,
                        children![(
                            Node {
                                position_type: PositionType::Absolute,
                                left: percent(0),
                                width: px(THUMB),
                                height: percent(100),
                                border: UiRect::all(px(2)),
                                border_radius: BorderRadius::all(px(5)),
                                ..default()
                            },
                            BackgroundColor(GOOD),
                            BorderColor::all(TEXT),
                            SliderThumb,
                            RestockThumb(index),
                        )],
                    ),
                ],
            ),
            (
                Text::new(""),
                font(SMALL, 600),
                TextColor(MUTED),
                RestockLabel(index),
                Pickable::IGNORE,
            ),
        ],
    )
}

/// The label under the slider.
fn label(room: &RestockRoom, chosen: u32, cost: Money, unit: &str, slot: &StockSlot) -> (String, Color) {
    let unit = crate::inspector::plural(unit, chosen);
    if slot.next_good.is_some() {
        return ("Restocking resumes with the next shelf item".into(), MUTED);
    }
    if slot.incoming > 0 {
        return ("An order is on its way".into(), MUTED);
    }
    if room.room == 0 {
        return ("Full".into(), MUTED);
    }
    if room.max == 0 {
        return ("Not enough money for even one".into(), BAD);
    }
    let line = format!("Order {chosen} {unit} \u{00B7} {}", cost.times(chosen));
    if room.max < room.room {
        (format!("{line}  \u{00B7}  can afford {}", room.max), WARN)
    } else {
        (line, TEXT)
    }
}

/// Moves each slider, its thumb and its bands, and writes its label.
#[allow(clippy::too_many_arguments)]
pub fn refresh_restock_sliders(
    mut commands: Commands,
    selection: Res<Selection>,
    data: Res<GameData>,
    wallet: Option<Res<Wallet>>,
    modifiers: Option<Res<Modifiers>>,
    amounts: Res<RestockAmounts>,
    stocks: Query<&Stock>,
    sliders: Query<(Entity, &RestockSlider, &SliderValue, &SliderRange)>,
    mut thumbs: Query<(&RestockThumb, &mut Node, &mut BackgroundColor), Without<RestockBand>>,
    mut bands: Query<(&RestockBand, &mut Node), Without<RestockThumb>>,
    mut labels: Query<(&RestockLabel, &mut Text, &mut TextColor)>,
) {
    for (entity, slider, value, range) in &sliders {
        let index = slider.0;
        let Some((object, room, cost)) = slot_room(
            index,
            &selection,
            &stocks,
            &data,
            wallet.as_deref(),
            modifiers.as_deref(),
        ) else {
            continue;
        };
        let chosen = room.chosen(amounts.0.get(&(object, index)).copied());
        let end = room.capacity.max(1) as f32;
        if range.start() != 0.0 || range.end() != end {
            commands.entity(entity).insert(SliderRange::new(0.0, end));
        }
        let level = (room.have + chosen) as f32;
        if (value.0 - level).abs() > 0.5 {
            commands.entity(entity).insert(SliderValue(level));
        }
        let fraction = |units: u32| (units as f32 / end).clamp(0.0, 1.0) * 100.0;
        let spans = [
            (Band::Have, 0, room.have),
            (Band::Order, room.have, room.have + chosen),
            (Band::Unaffordable, room.have + room.max, room.capacity),
        ];
        for (band, mut node) in &mut bands {
            if band.0 != index {
                continue;
            }
            let Some(&(_, from, to)) = spans.iter().find(|(which, ..)| *which == band.1) else {
                continue;
            };
            let left = percent(fraction(from));
            let width = percent(fraction(to.max(from)) - fraction(from));
            if node.left != left {
                node.left = left;
            }
            if node.width != width {
                node.width = width;
            }
        }
        let tone = if room.max == 0 { FAINT } else { GOOD };
        for (thumb, mut node, mut background) in &mut thumbs {
            if thumb.0 != index {
                continue;
            }
            let left = percent(fraction(room.have + chosen));
            if node.left != left {
                node.left = left;
            }
            background.set_if_neq(BackgroundColor(tone));
        }
        let Some(slot) = stocks.get(object).ok().and_then(|s| s.slots.get(index)) else {
            continue;
        };
        let unit = data.good(&slot.good).map_or("unit", |g| g.unit.as_str());
        let (line, color) = label(&room, chosen, cost, unit, slot);
        for (label, mut text, mut text_color) in &mut labels {
            if label.0 != index {
                continue;
            }
            if text.0 != line {
                text.0.clone_from(&line);
            }
            text_color.set_if_neq(TextColor(color));
        }
    }
}

/// A drag or click on a slider: the level under the pointer becomes the
/// amount to order, held between nothing and the most the wallet covers.
pub fn on_restock_slider_change(
    change: On<ValueChange<f32>>,
    sliders: Query<&RestockSlider>,
    selection: Res<Selection>,
    data: Res<GameData>,
    wallet: Option<Res<Wallet>>,
    modifiers: Option<Res<Modifiers>>,
    stocks: Query<&Stock>,
    mut amounts: ResMut<RestockAmounts>,
) {
    let Ok(slider) = sliders.get(change.source) else {
        return;
    };
    let Some((object, room, _)) = slot_room(
        slider.0,
        &selection,
        &stocks,
        &data,
        wallet.as_deref(),
        modifiers.as_deref(),
    ) else {
        return;
    };
    let level = change.value.max(0.0).round() as u32;
    let units = level.saturating_sub(room.have).min(room.max);
    if units >= room.max {
        // At the most: follow the wallet and the slot again.
        amounts.0.remove(&(object, slider.0));
    } else {
        amounts.0.insert((object, slider.0), units);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(units: u32, incoming: u32, capacity: u32) -> StockSlot {
        StockSlot {
            good: "hyperdiesel".into(),
            units,
            capacity,
            price: Money::ZERO,
            auto_restock: false,
            incoming,
            due: None,
            cannot_afford: false,
            next_good: None,
        }
    }

    #[test]
    fn the_most_is_the_room_or_what_the_wallet_covers() {
        let cost = Money::hundredths(95);
        let rich = RestockRoom::of(&slot(300, 0, 1500), cost, Money::credits(10_000));
        assert_eq!((rich.have, rich.room, rich.max), (300, 1200, 1200));
        let poor = RestockRoom::of(&slot(0, 0, 1500), cost, Money::credits(95));
        assert_eq!((poor.room, poor.max), (1500, 100));
        let broke = RestockRoom::of(&slot(0, 0, 1500), cost, Money::credits(-3));
        assert_eq!(broke.max, 0);
    }

    #[test]
    fn a_dragged_amount_never_passes_the_most() {
        let room = RestockRoom::of(&slot(0, 0, 100), Money::credits(1), Money::credits(40));
        assert_eq!(room.chosen(None), 40);
        assert_eq!(room.chosen(Some(25)), 25);
        assert_eq!(room.chosen(Some(80)), 40, "the wallet shrank since the drag");
    }
}
