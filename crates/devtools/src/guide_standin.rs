//! `--guide-standin`: a guide and an introduction made up on this client,
//! shaped like the server's, for screenshots of the guide card and its
//! pointers when the server has no guide to send. Nothing reaches the
//! server: skipping and reopening change only this copy, and at
//! [`COMPLETE_AT`] seconds the focused step and the one after it are marked
//! done here, to show their toasts queueing.
//!
//! Its steps point at what the inherited station's problems would be (the
//! fuel tank, the drink cabinets, the staff panel), so with `--demo-mess`
//! there is something in the port for most of them to find.

use bevy::prelude::*;
use protocol::coords::TilePos;
use protocol::economy::Money;
use ui::guide::{
    ChapterView, ControlTarget, GuideAction, GuideView, HudTarget, Pointer, StepDone, StepStatus,
    StepView, ToolTarget,
};
use ui::intro::IntroView;

/// When the stand-in finishes two steps, in seconds after start.
pub const COMPLETE_AT: f32 = 14.0;

pub struct GuideStandinPlugin;

impl Plugin for GuideStandinPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, insert_standin)
            .add_systems(Update, (play_standin, complete_standin));
    }
}

fn step(
    id: &str,
    title: &str,
    hint: &str,
    status: StepStatus,
    progress: Option<(u32, u32)>,
    reward: i64,
    pointer: Pointer,
) -> StepView {
    StepView {
        id: id.into(),
        title: title.into(),
        hint: hint.into(),
        status,
        progress,
        reward: Money::credits(reward),
        pointer,
    }
}

/// The stand-in guide.
pub fn standin_guide() -> GuideView {
    use StepStatus::*;
    GuideView {
        chapters: vec![
            ChapterView {
                name: "Under new management".into(),
                steps: vec![
                    step(
                        "welcome",
                        "Look around the station",
                        "",
                        Done,
                        None,
                        0,
                        Pointer::None,
                    ),
                    step(
                        "fuel",
                        "Get fuel back in the tank",
                        "The tank is bone dry and nobody turned restocking on. Select the tank and switch on auto-restock.",
                        Active,
                        None,
                        150,
                        Pointer::Control {
                            control: ControlTarget::AutoRestock,
                            object: Some(Box::new(Pointer::Kind("fuel_tank".into()))),
                        },
                    ),
                    step(
                        "drinks",
                        "Bring drink prices down",
                        "Customers balk at these prices. Drop each drink to its fair price or below.",
                        Active,
                        Some((1, 3)),
                        100,
                        Pointer::Control {
                            control: ControlTarget::Price,
                            object: Some(Box::new(Pointer::Kind("drink_cabinet".into()))),
                        },
                    ),
                    step(
                        "technician",
                        "Get the food cabinet fixed",
                        "It broke before you arrived. Hire a technician from the Staff panel.",
                        Active,
                        None,
                        100,
                        Pointer::Hud(HudTarget::Staff),
                    ),
                    step(
                        "walled",
                        "Free the walled-in cabinet",
                        "",
                        Locked,
                        None,
                        100,
                        Pointer::Object(TilePos::new(80, 76, 0)),
                    ),
                    step(
                        "bench",
                        "Build a Tinkering Bench",
                        "",
                        Locked,
                        None,
                        200,
                        Pointer::Tool(ToolTarget::Objects(Some("research_bench".into()))),
                    ),
                ],
            },
            ChapterView {
                name: "Growing the port".into(),
                steps: vec![step(
                    "pad",
                    "Build a second landing pad",
                    "",
                    Locked,
                    None,
                    300,
                    Pointer::Tool(ToolTarget::Objects(Some("landing_pad".into()))),
                )],
            },
        ],
        dismissed: false,
    }
}

fn insert_standin(mut commands: Commands) {
    warn!("guide-standin: showing a made-up guide on this client only (dev stand-in)");
    commands.insert_resource(standin_guide());
    commands.insert_resource(IntroView {
        id: "standin".into(),
        name: "Dusty Flats Gas & Go".into(),
        text: "Congratulations! Great-uncle Vorn has left you his gas station. It still runs, \
               mostly: the tank is dry, the prices are a scandal and something is living in \
               the bin. Sort it out and the ships will come."
            .into(),
    });
}

/// Applies the player's skips and reopenings to the stand-in.
fn play_standin(mut actions: MessageReader<GuideAction>, mut view: ResMut<GuideView>) {
    for action in actions.read() {
        info!("guide-standin: {action:?}");
        match action {
            GuideAction::SkipStep(id) => {
                if let Some(step) = view
                    .chapters
                    .iter_mut()
                    .flat_map(|c| c.steps.iter_mut())
                    .find(|s| s.id == *id)
                {
                    step.status = StepStatus::Skipped;
                }
                unlock_next(&mut view);
            }
            GuideAction::SkipGuide => view.dismissed = true,
            GuideAction::Reopen => view.dismissed = false,
        }
    }
}

/// Opens the next locked step, as the server would.
fn unlock_next(view: &mut GuideView) {
    if let Some(next) = view
        .chapters
        .iter_mut()
        .flat_map(|c| c.steps.iter_mut())
        .find(|s| s.status == StepStatus::Locked)
    {
        next.status = StepStatus::Active;
    }
}

/// At [`COMPLETE_AT`], two steps are done at once.
fn complete_standin(
    time: Res<Time<Real>>,
    mut view: ResMut<GuideView>,
    mut done: MessageWriter<StepDone>,
    mut finished: Local<bool>,
) {
    if *finished || time.elapsed_secs() < COMPLETE_AT {
        return;
    }
    *finished = true;
    for id in ["fuel", "drinks"] {
        let Some(step) = view
            .chapters
            .iter_mut()
            .flat_map(|c| c.steps.iter_mut())
            .find(|s| s.id == id && s.status == StepStatus::Active)
        else {
            continue;
        };
        step.status = StepStatus::Done;
        if let Some((_, want)) = step.progress {
            step.progress = Some((want, want));
        }
        warn!("guide-standin: marking {} done (dev stand-in)", step.title);
        done.write(StepDone {
            id: step.id.clone(),
            title: step.title.clone(),
            reward: step.reward,
        });
    }
    unlock_next(&mut view);
}
