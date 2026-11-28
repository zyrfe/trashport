//! Keeps this client's [`GuideView`] and [`IntroView`] from the server's
//! replicated [`GuideState`] and [`ScenarioInfo`], sends the player's
//! [`GuideAction`]s as [`GuideCommand`]s, and turns the server's
//! [`GuideStepCompleted`] into [`StepDone`] toasts.
//!
//! The guide card and its pointers draw the view, not the replicated types,
//! so a dev stand-in (`--guide-standin`) can feed them on its own; while
//! the server publishes no guide, nothing is sent to it.

use bevy::prelude::*;
use protocol::guide::{
    BuildTool, GuideCommand, GuideDefs, GuidePointer, GuideState, GuideStepCompleted, HudPanel,
    InspectorControl, PointerDef, StepState,
};
use protocol::scenario::ScenarioInfo;

use crate::guide::{
    ChapterView, ControlTarget, GuideAction, GuideView, HudTarget, Pointer, StepDone, StepStatus,
    StepView, ToolTarget,
};
use crate::intro::IntroView;

pub struct GuideSyncPlugin;

impl Plugin for GuideSyncPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (sync_guide, sync_intro, send_actions, hear_completions),
        );
    }
}

/// What a server pointer means on this client.
pub fn pointer_of(pointer: &GuidePointer) -> Pointer {
    match pointer {
        GuidePointer::Nothing => Pointer::None,
        GuidePointer::Object { tile } => Pointer::Object(*tile),
        GuidePointer::ObjectKind { object } => Pointer::Kind(object.clone()),
        GuidePointer::Panel(panel) => Pointer::Hud(match panel {
            HudPanel::Staff => HudTarget::Staff,
            HudPanel::Research => HudTarget::Research,
            HudPanel::Ledger => HudTarget::Ledger,
            HudPanel::Rooms => HudTarget::Rooms,
            HudPanel::Port => HudTarget::Port,
            HudPanel::Overlay => HudTarget::Overlay,
            HudPanel::Sign => HudTarget::Sign,
        }),
        GuidePointer::BuildTool(tool) => Pointer::Tool(match tool {
            BuildTool::Floor => ToolTarget::Floor,
            BuildTool::Wall => ToolTarget::Wall,
            BuildTool::Object(id) => ToolTarget::Objects(Some(id.clone())),
            BuildTool::Room(id) => ToolTarget::Rooms(Some(id.clone())),
            BuildTool::Bulldoze => ToolTarget::Bulldoze,
        }),
        GuidePointer::Inspector { control, object } => Pointer::Control {
            control: match control {
                InspectorControl::Price => ControlTarget::Price,
                InspectorControl::AutoRestock => ControlTarget::AutoRestock,
                InspectorControl::RestockNow => ControlTarget::RestockNow,
                InspectorControl::LandingFee => ControlTarget::LandingFee,
            },
            object: object.map(|tile| Box::new(Pointer::Object(tile))),
        },
    }
}

/// What a step's pointer in `guide.ron` means without the server's help:
/// for a step the server has not opened yet (it resolves pointers only for
/// active steps), which `--guide-step` can still put in focus.
pub fn pointer_of_def(def: &PointerDef) -> Pointer {
    let server = match def {
        PointerDef::Nothing => GuidePointer::Nothing,
        PointerDef::Object(selector) => selector
            .object()
            .map_or(GuidePointer::Nothing, |id| GuidePointer::ObjectKind {
                object: id.to_owned(),
            }),
        PointerDef::ObjectKind(id) => GuidePointer::ObjectKind { object: id.clone() },
        PointerDef::Panel(panel) => GuidePointer::Panel(*panel),
        PointerDef::BuildTool(tool) => GuidePointer::BuildTool(tool.clone()),
        PointerDef::Inspector { control, object } => {
            let pointer = pointer_of(&GuidePointer::Inspector {
                control: *control,
                object: None,
            });
            return match (pointer, object.as_ref().and_then(|s| s.object())) {
                (Pointer::Control { control, .. }, Some(id)) => Pointer::Control {
                    control,
                    object: Some(Box::new(Pointer::Kind(id.to_owned()))),
                },
                (pointer, _) => pointer,
            };
        }
    };
    pointer_of(&server)
}

/// This client's view of the server's guide. Steps not open yet borrow
/// their pointer from `defs`.
pub fn view_of(state: &GuideState, defs: Option<&GuideDefs>) -> GuideView {
    let chapters = state
        .chapters
        .iter()
        .map(|chapter| ChapterView {
            name: chapter.title.clone(),
            steps: state
                .steps
                .iter()
                .filter(|step| step.chapter == chapter.id)
                .map(|step| StepView {
                    id: step.id.clone(),
                    title: step.title.clone(),
                    hint: step.hint.clone(),
                    status: match step.state {
                        StepState::Locked => StepStatus::Locked,
                        StepState::Active => StepStatus::Active,
                        StepState::Done => StepStatus::Done,
                        StepState::Skipped => StepStatus::Skipped,
                    },
                    progress: step.progress.map(|p| {
                        (
                            p.current.max(0.0).round() as u32,
                            p.target.max(0.0).round() as u32,
                        )
                    }),
                    reward: step.reward,
                    pointer: match (&step.pointer, step.state, defs.and_then(|d| d.step(&step.id))) {
                        (GuidePointer::Nothing, StepState::Locked, Some(def)) => {
                            pointer_of_def(&def.pointer)
                        }
                        (pointer, ..) => pointer_of(pointer),
                    },
                })
                .collect(),
        })
        .filter(|chapter| !chapter.steps.is_empty())
        .collect();
    GuideView {
        chapters,
        dismissed: state.dismissed,
    }
}

/// The command for a player's action.
pub fn command_of(action: &GuideAction) -> GuideCommand {
    match action {
        GuideAction::SkipStep(id) => GuideCommand::SkipStep(id.clone()),
        GuideAction::SkipGuide => GuideCommand::SkipGuide,
        GuideAction::Reopen => GuideCommand::Reopen,
    }
}

fn sync_guide(
    mut commands: Commands,
    state: Option<Res<GuideState>>,
    data: Option<Res<protocol::defs::GameData>>,
    view: Option<ResMut<GuideView>>,
) {
    let Some(state) = state else { return };
    if !state.is_changed() {
        return;
    }
    let next = view_of(&state, data.as_deref().map(|d| &d.guide));
    match view {
        Some(mut view) => {
            view.set_if_neq(next);
        }
        None => commands.insert_resource(next),
    }
}

fn sync_intro(
    mut commands: Commands,
    info: Option<Res<ScenarioInfo>>,
    view: Option<ResMut<IntroView>>,
) {
    let Some(info) = info else { return };
    if !info.is_changed() {
        return;
    }
    let next = IntroView {
        id: info.id.clone(),
        name: info.name.clone(),
        text: info.intro.clone(),
    };
    match view {
        Some(mut view) => {
            view.set_if_neq(next);
        }
        None => commands.insert_resource(next),
    }
}

/// Sends the player's actions to the server, when it has a guide.
fn send_actions(
    state: Option<Res<GuideState>>,
    mut actions: MessageReader<GuideAction>,
    mut send: MessageWriter<GuideCommand>,
) {
    for action in actions.read() {
        if state.is_some() {
            info!("guide: {action:?}");
            send.write(command_of(action));
        }
    }
}

fn hear_completions(
    mut completed: MessageReader<GuideStepCompleted>,
    mut done: MessageWriter<StepDone>,
) {
    for step in completed.read() {
        done.write(StepDone {
            id: step.step.clone(),
            title: step.title.clone(),
            reward: step.reward,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::coords::TilePos;
    use protocol::economy::Money;
    use protocol::guide::{GuideChapter, GuideStep, StepProgress};

    #[test]
    fn the_view_groups_steps_by_chapter() {
        let step = |id: &str, chapter: &str, state| GuideStep {
            id: id.into(),
            chapter: chapter.into(),
            title: id.to_uppercase(),
            hint: String::new(),
            state,
            progress: Some(StepProgress {
                current: 1.6,
                target: 3.0,
            }),
            reward: Money::credits(50),
            pointer: GuidePointer::Inspector {
                control: InspectorControl::Price,
                object: Some(TilePos::new(4, 5, 0)),
            },
        };
        let state = GuideState {
            chapters: vec![
                GuideChapter {
                    id: "a".into(),
                    title: "First".into(),
                },
                GuideChapter {
                    id: "b".into(),
                    title: "Second".into(),
                },
            ],
            steps: vec![
                step("one", "a", StepState::Done),
                step("two", "b", StepState::Active),
                step("three", "b", StepState::Locked),
            ],
            dismissed: false,
            finished: false,
        };
        let view = view_of(&state, None);
        assert_eq!(view.chapters.len(), 2);
        assert_eq!(view.current_chapter().unwrap().name, "Second");
        let two = view.step("two").unwrap();
        assert_eq!(two.progress, Some((2, 3)));
        assert_eq!(
            two.pointer,
            Pointer::Control {
                control: ControlTarget::Price,
                object: Some(Box::new(Pointer::Object(TilePos::new(4, 5, 0)))),
            }
        );
    }
}
