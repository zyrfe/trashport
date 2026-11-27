//! Simulation time and game speed.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Simulation ticks per real second at normal speed.
pub const TICKS_PER_SECOND: f64 = 10.0;
/// Ticks in one game day. 3600 ticks is six real minutes at normal speed.
pub const TICKS_PER_DAY: u64 = 3600;
/// The clock starts at this time of day, in minutes after midnight.
pub const DAY_START_MINUTE: u64 = 6 * 60;

/// How fast the simulation runs. Ordered from slowest to fastest.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum GameSpeed {
    Paused,
    #[default]
    Normal,
    Fast,
    Fastest,
}

impl GameSpeed {
    pub const ALL: [GameSpeed; 4] = [
        GameSpeed::Paused,
        GameSpeed::Normal,
        GameSpeed::Fast,
        GameSpeed::Fastest,
    ];

    /// Multiplier on the tick rate: 0, 1, 2 or 3.
    pub fn multiplier(self) -> u32 {
        match self {
            GameSpeed::Paused => 0,
            GameSpeed::Normal => 1,
            GameSpeed::Fast => 2,
            GameSpeed::Fastest => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GameSpeed::Paused => "Paused",
            GameSpeed::Normal => "1x",
            GameSpeed::Fast => "2x",
            GameSpeed::Fastest => "3x",
        }
    }
}

/// The game clock. A replicated resource owned by the server.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GameClock {
    /// Simulation ticks run since the game started.
    pub tick: u64,
    /// The speed the simulation is running at, after resolving every player's request.
    pub speed: GameSpeed,
}

impl GameClock {
    fn minutes_since_start(&self) -> u64 {
        DAY_START_MINUTE + self.tick * 24 * 60 / TICKS_PER_DAY
    }

    /// Day number, starting at 1.
    pub fn day(&self) -> u64 {
        self.minutes_since_start() / (24 * 60) + 1
    }

    /// Minutes since midnight, 0..1440.
    pub fn minute_of_day(&self) -> u32 {
        (self.minutes_since_start() % (24 * 60)) as u32
    }

    pub fn hour(&self) -> u32 {
        self.minute_of_day() / 60
    }

    pub fn minute(&self) -> u32 {
        self.minute_of_day() % 60
    }

    /// Fraction of the day elapsed, 0.0 at midnight.
    pub fn day_fraction(&self) -> f32 {
        self.minute_of_day() as f32 / (24.0 * 60.0)
    }
}

/// Command: the sending player asks for a game speed. With more than one
/// player connected the game runs at the slowest requested speed and pausing
/// is refused.
///
/// Registered as a replicon client message by the `clock` crate.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SetSpeed(pub GameSpeed);

/// The speed a player has asked for. Replicated on the player entity.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct SpeedRequest(pub GameSpeed);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_starts_at_six_on_day_one() {
        let mut clock = GameClock::default();
        assert_eq!((clock.day(), clock.hour(), clock.minute()), (1, 6, 0));
        clock.tick = TICKS_PER_DAY * 3 / 4;
        assert_eq!((clock.day(), clock.hour()), (2, 0));
    }
}
