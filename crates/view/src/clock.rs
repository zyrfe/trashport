//! A smooth estimate of the simulation tick on the client.
//!
//! The server replicates [`GameClock`] once per server frame, so the whole
//! tick number arrives in steps. Anything animated from ticks (ships landing,
//! thought bubbles fading) reads [`SmoothTick`] instead, which advances every
//! frame at the game speed and is pulled gently towards each received tick.

use bevy::prelude::*;
use protocol::clock::{GameClock, TICKS_PER_SECOND};

/// The client's fractional estimate of the current simulation tick.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct SmoothTick {
    /// Estimated tick, with a fractional part.
    pub tick: f64,
    /// Ticks per real second at the current speed.
    pub rate: f64,
    synced: bool,
}

impl SmoothTick {
    /// Seconds of game time (at normal speed) since `tick`.
    pub fn seconds_since(&self, tick: u64) -> f32 {
        ((self.tick - tick as f64) / TICKS_PER_SECOND) as f32
    }

    /// Fraction of the way from `start` to `end`, clamped to 0..=1.
    pub fn progress(&self, start: u64, end: u64) -> f32 {
        if end <= start {
            return 1.0;
        }
        ((self.tick - start as f64) / (end - start) as f64).clamp(0.0, 1.0) as f32
    }

    /// Advances the estimate by `dt` real seconds towards the received `clock`.
    pub fn advance(&mut self, clock: &GameClock, dt: f64) {
        self.rate = TICKS_PER_SECOND * clock.speed.multiplier() as f64;
        let received = clock.tick as f64;
        // The received tick is the last whole tick the server finished; the
        // true time lies somewhere in the tick after it while running.
        let target = if self.rate > 0.0 {
            received + 0.5
        } else {
            received
        };
        if self.synced && self.rate == 0.0 {
            return;
        }
        self.tick += dt * self.rate;
        let error = target - self.tick;
        if !self.synced || error.abs() > (self.rate * 0.75).max(4.0) {
            self.tick = target;
            self.synced = true;
            return;
        }
        // Converge in about a quarter of a second without visible jumps.
        self.tick += error * (dt * 4.0).min(1.0);
    }
}

pub(crate) fn advance_smooth_tick(
    time: Res<Time<Real>>,
    clock: Option<Res<GameClock>>,
    mut smooth: ResMut<SmoothTick>,
) {
    let Some(clock) = clock else { return };
    smooth.advance(&clock, time.delta_secs_f64().min(0.25));
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::clock::GameSpeed;

    #[test]
    fn follows_the_clock_smoothly() {
        let mut smooth = SmoothTick::default();
        let mut clock = GameClock {
            tick: 100,
            speed: GameSpeed::Fastest,
        };
        smooth.advance(&clock, 0.016);
        assert!((smooth.tick - 100.5).abs() < 1e-6, "snaps on first sync");
        // A second of frames at 3x with the clock arriving in steps.
        for frame in 0..60 {
            if frame % 2 == 0 {
                clock.tick = 100 + (frame as u64).div_ceil(2);
            }
            smooth.advance(&clock, 1.0 / 60.0);
        }
        assert!((smooth.tick - 130.0).abs() < 2.0, "tick {}", smooth.tick);
        assert!((smooth.rate - 30.0).abs() < 1e-9);
    }

    #[test]
    fn paused_tick_stays_frozen_and_resumes() {
        let mut smooth = SmoothTick::default();
        let mut clock = GameClock {
            tick: 100,
            speed: GameSpeed::Normal,
        };
        smooth.advance(&clock, 0.016);
        let frozen = smooth.tick;
        clock.speed = GameSpeed::Paused;
        for _ in 0..60 {
            smooth.advance(&clock, 0.016);
        }
        assert_eq!(smooth.tick, frozen);
        clock.speed = GameSpeed::Normal;
        smooth.advance(&clock, 0.016);
        assert!(smooth.tick > frozen);
    }

    #[test]
    fn progress_is_clamped() {
        let smooth = SmoothTick {
            tick: 15.0,
            rate: 10.0,
            synced: true,
        };
        assert_eq!(smooth.progress(10, 20), 0.5);
        assert_eq!(smooth.progress(20, 30), 0.0);
        assert_eq!(smooth.progress(0, 10), 1.0);
        assert_eq!(smooth.progress(10, 10), 1.0);
    }
}

/// Real-time visual phases that freeze with the replicated game clock.
#[derive(Default, Debug)]
pub struct AnimationTime;

pub(crate) fn advance_animation_time(
    real: Res<Time<Real>>,
    clock: Option<Res<GameClock>>,
    mut time: ResMut<Time<AnimationTime>>,
) {
    let paused = clock.is_some_and(|clock| clock.speed == protocol::clock::GameSpeed::Paused);
    time.advance_by(if paused {
        std::time::Duration::ZERO
    } else {
        real.delta()
    });
}

pub(crate) fn pause_animations(
    clock: Option<Res<GameClock>>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let paused = clock.is_some_and(|clock| clock.speed == protocol::clock::GameSpeed::Paused);
    for mut player in &mut players {
        if paused {
            player.pause_all();
        } else {
            player.resume_all();
        }
    }
}
