//! The price slider under a price's steppers: a track from nothing to twice
//! the fair price, banded into cheap, fair and pricey, with a tick at the
//! wholesale cost. Dragging or clicking it sets the price, snapped to the
//! same steps as the `-` and `+` buttons.
//!
//! The bands follow how customers decide (see `economy::tuning`): almost
//! everyone pays up to 0.85 x fair, most pay up to 1.2 x fair, and beyond
//! that refusals climb fast. Research that raises customers' price
//! tolerance stretches the whole track with it.

use bevy::prelude::*;
use bevy::ui_widgets::{
    Slider, SliderOrientation, SliderPrecision, SliderRange, SliderStep, SliderThumb,
    SliderValue, TrackClick, ValueChange,
};
use buildtools::Selection;
use protocol::defs::GameData;
use protocol::economy::{GoodDef, GoodKind, Money, Stock};
use protocol::research::{Factor, Modifiers};

use crate::inspector::{PendingPrices, StepTarget, fuel_price, price_step, slot_price_of};
use crate::style::*;

/// The track's right end, as a multiple of the fair price.
pub const TRACK_END: f64 = 2.0;
/// Below this multiple of the fair price, the price is cheap.
pub const CHEAP_BELOW: f64 = 0.85;
/// Above this multiple of the fair price, the price is pricey.
pub const PRICEY_ABOVE: f64 = 1.2;
/// Above this multiple of the fair price, few customers buy at all.
pub const FAR_ABOVE: f64 = 1.5;

/// Thumb width in logical pixels.
const THUMB: f32 = 14.0;
const HEIGHT: f32 = 24.0;
const RAIL: f32 = 8.0;

/// Tint of the cheap band.
pub const CHEAP: Color = Color::srgb(0.42, 0.72, 0.98);

/// Where a price sits against what customers will pay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PriceZone {
    /// Nearly everyone buys; there is money left on the table.
    Cheap,
    /// Most customers buy and the margin is near its best.
    Fair,
    /// Some customers refuse.
    Pricey,
    /// Few customers buy.
    FarAbove,
}

impl PriceZone {
    pub fn color(self) -> Color {
        match self {
            PriceZone::Cheap => CHEAP,
            PriceZone::Fair => GOOD,
            PriceZone::Pricey => WARN,
            PriceZone::FarAbove => BAD,
        }
    }
}

/// The zone of `price` for a good with `fair` price, with research's price
/// tolerance `factor` (1.0 untouched).
pub fn price_zone(price: Money, fair: Money, factor: f64) -> PriceZone {
    let fair = fair.0.max(1) as f64 * factor;
    let ratio = price.0 as f64 / fair;
    if ratio > FAR_ABOVE {
        PriceZone::FarAbove
    } else if ratio > PRICEY_ABOVE {
        PriceZone::Pricey
    } else if ratio < CHEAP_BELOW {
        PriceZone::Cheap
    } else {
        PriceZone::Fair
    }
}

/// Research's price tolerance factor, 1.0 without research.
pub fn tolerance(modifiers: Option<&Modifiers>) -> f64 {
    modifiers.map_or(1.0, |m| m.get(Factor::PriceTolerance) as f64)
}

/// `value` rounded to the nearest multiple of `step`, never negative.
pub fn snap_to_step(value: f64, step: Money) -> Money {
    let step = step.0.max(1) as f64;
    Money(((value / step).round() * step).max(0.0) as i64)
}

/// The slider for a price. Its value is the price in hundredths.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PriceSlider(pub StepTarget);

/// The slider's thumb, tinted by the zone the price is in.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PriceThumb(pub StepTarget);

/// The tick at the wholesale cost: below it every sale loses money.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct CostTick(pub StepTarget);

/// A price chosen on a slider, for `apply_steps` to send.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct PriceSet {
    pub target: StepTarget,
    pub price: Money,
}

/// The bands as (zone, start, end) in fractions of the track.
fn bands() -> [(PriceZone, f32, f32); 3] {
    let cheap = (CHEAP_BELOW / TRACK_END) as f32;
    let pricey = (PRICEY_ABOVE / TRACK_END) as f32;
    [
        (PriceZone::Cheap, 0.0, cheap),
        (PriceZone::Fair, cheap, pricey),
        (PriceZone::Pricey, pricey, 1.0),
    ]
}

/// One coloured band of the rail.
fn band((zone, start, end): (PriceZone, f32, f32)) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: percent(start * 100.0),
            width: percent((end - start) * 100.0),
            height: percent(100),
            ..default()
        },
        BackgroundColor(zone.color().with_alpha(0.55)),
        Pickable::IGNORE,
    )
}

/// A band's name, centred under it.
fn band_label((zone, start, end): (PriceZone, f32, f32)) -> impl Bundle {
    let name = match zone {
        PriceZone::Cheap => "Cheap",
        PriceZone::Fair => "Fair",
        PriceZone::Pricey | PriceZone::FarAbove => "Pricey",
    };
    (
        Node {
            position_type: PositionType::Absolute,
            left: percent(start * 100.0),
            width: percent((end - start) * 100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        children![text_colored(name, 12.5, 700, zone.color().with_alpha(0.85))],
    )
}

/// The slider and its zone labels, `width` logical pixels wide.
pub fn price_slider(target: StepTarget, width: f32) -> impl Bundle {
    let travel = width - THUMB;
    let [cheap, fair, pricey] = bands();
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(1),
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
                SliderStep(10.0),
                SliderPrecision(0),
                PriceSlider(target),
                children![
                    // The coloured bands, inset by half a thumb at each end
                    // so a band's edge lines up with the thumb's centre.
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
                        children![band(cheap), band(fair), band(pricey)],
                    ),
                    // The fair price, at the middle of the track.
                    (
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(THUMB / 2.0 + travel / TRACK_END as f32 - 1.0),
                            top: px(3),
                            width: px(2),
                            height: px(HEIGHT - 6.0),
                            ..default()
                        },
                        BackgroundColor(TEXT.with_alpha(0.7)),
                        Pickable::IGNORE,
                    ),
                    (
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(THUMB / 2.0 - 1.5),
                            top: px(2),
                            width: px(3),
                            height: px(HEIGHT - 4.0),
                            border_radius: BorderRadius::all(px(1.5)),
                            ..default()
                        },
                        BackgroundColor(TEXT_DARK),
                        CostTick(target),
                        Pickable::IGNORE,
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
                            PriceThumb(target),
                        )],
                    ),
                ],
            ),
            (
                Node {
                    width: px(width),
                    height: px(16),
                    padding: UiRect::horizontal(px(THUMB / 2.0)),
                    ..default()
                },
                Pickable::IGNORE,
                children![(
                    Node {
                        width: percent(100),
                        height: percent(100),
                        ..default()
                    },
                    Pickable::IGNORE,
                    children![band_label(cheap), band_label(fair), band_label(pricey)],
                )],
            ),
        ],
    )
}

/// The current price and good behind a slider's target.
fn target_price<'a>(
    target: StepTarget,
    selection: &Selection,
    data: &'a GameData,
    pending: &PendingPrices,
    stocks: &Query<(Entity, &protocol::build::PlacedObject, &Stock)>,
) -> Option<(Money, &'a GoodDef)> {
    match target {
        StepTarget::Slot(index) => {
            let entity = selection.entity?;
            let (_, _, stock) = stocks.get(entity).ok()?;
            let good = data.good(&stock.slots.get(index)?.good)?;
            Some((slot_price_of(pending, entity, stock, index)?, good))
        }
        StepTarget::Fuel => fuel_price(stocks.iter(), data, pending),
        StepTarget::LandingFee => None,
    }
}

/// Moves each slider, its thumb and its cost tick to the current price.
pub fn refresh_price_sliders(
    mut commands: Commands,
    selection: Res<Selection>,
    data: Res<GameData>,
    modifiers: Option<Res<Modifiers>>,
    pending: Res<PendingPrices>,
    stocks: Query<(Entity, &protocol::build::PlacedObject, &Stock)>,
    sliders: Query<(Entity, &PriceSlider, &SliderValue, &SliderRange, &ComputedNode)>,
    mut thumbs: Query<(&PriceThumb, &mut Node, &mut BackgroundColor), Without<CostTick>>,
    mut ticks: Query<(&CostTick, &mut Node), Without<PriceThumb>>,
) {
    let factor = tolerance(modifiers.as_deref());
    for (entity, slider, value, range, computed) in &sliders {
        let Some((price, good)) = target_price(slider.0, &selection, &data, &pending, &stocks)
        else {
            continue;
        };
        let end = (good.fair_price.0.max(1) as f64 * factor * TRACK_END) as f32;
        if range.start() != 0.0 || range.end() != end {
            commands.entity(entity).insert(SliderRange::new(0.0, end));
        }
        let step = price_step(price, good.kind);
        if (value.0 - price.0 as f32).abs() > 0.5 {
            commands.entity(entity).insert(SliderValue(price.0 as f32));
        }
        // Keyboard steps follow the button steps.
        commands.entity(entity).insert(SliderStep(step.0 as f32));
        let at = (price.0 as f32 / end).clamp(0.0, 1.0);
        let zone = price_zone(price, good.fair_price, factor);
        for (thumb, mut node, mut background) in &mut thumbs {
            if thumb.0 != slider.0 {
                continue;
            }
            let left = percent(at * 100.0);
            if node.left != left {
                node.left = left;
            }
            background.set_if_neq(BackgroundColor(zone.color()));
        }
        // The cost tick sits in pixels, so it needs the laid-out width.
        let width = computed.size().x * computed.inverse_scale_factor();
        if width > 0.0 {
            let cost = (good.wholesale.0 as f32 / end).clamp(0.0, 1.0);
            let left = px(THUMB / 2.0 + cost * (width - THUMB) - 1.5);
            for (tick, mut node) in &mut ticks {
                if tick.0 == slider.0 && node.left != left {
                    node.left = left;
                }
            }
        }
    }
}

/// A drag or click on a slider: the price under the pointer, snapped to the
/// stepper's step.
pub fn on_price_slider_change(
    change: On<ValueChange<f32>>,
    sliders: Query<&PriceSlider>,
    selection: Res<Selection>,
    data: Res<GameData>,
    pending: Res<PendingPrices>,
    stocks: Query<(Entity, &protocol::build::PlacedObject, &Stock)>,
    mut prices: MessageWriter<PriceSet>,
) {
    let Ok(slider) = sliders.get(change.source) else {
        return;
    };
    let kind = target_price(slider.0, &selection, &data, &pending, &stocks)
        .map_or(GoodKind::Drink, |(_, good)| good.kind);
    let raw = Money(change.value.max(0.0).round() as i64);
    let price = snap_to_step(change.value as f64, price_step(raw, kind));
    prices.write(PriceSet {
        target: slider.0,
        price,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_follow_the_fair_price() {
        let fair = Money::hundredths(250);
        let zone = |p| price_zone(Money::hundredths(p), fair, 1.0);
        assert_eq!(zone(150), PriceZone::Cheap);
        assert_eq!(zone(220), PriceZone::Fair);
        assert_eq!(zone(250), PriceZone::Fair);
        assert_eq!(zone(300), PriceZone::Fair);
        assert_eq!(zone(320), PriceZone::Pricey);
        assert_eq!(zone(400), PriceZone::FarAbove);
        // Research that makes customers more tolerant widens the fair band.
        assert_eq!(price_zone(Money::hundredths(320), fair, 1.2), PriceZone::Fair);
    }

    #[test]
    fn snapping_rounds_to_the_nearest_step() {
        let step = Money::hundredths(10);
        assert_eq!(snap_to_step(244.0, step), Money::hundredths(240));
        assert_eq!(snap_to_step(246.0, step), Money::hundredths(250));
        assert_eq!(snap_to_step(-12.0, step), Money::ZERO);
    }
}
