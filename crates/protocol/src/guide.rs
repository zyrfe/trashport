//! Shared types for the `guide` crate. The guide: an ordered list of goals that introduces the game's mechanics, each with a typed condition, a hint and a reward.
//!
//! - **Data.** Steps are [`StepDef`]s in `assets/data/guide.ron`, grouped in
//!   [`ChapterDef`]s. Each has a typed [`GuideCondition`], an optional
//!   prerequisite, a reward in credits and a [`PointerDef`] saying what the
//!   client should draw attention to.
//! - **State.** The server publishes the replicated [`GuideState`]: every
//!   step of this game's guide in order, with its [`StepState`], its
//!   progress where it is countable, its reward and a resolved
//!   [`GuidePointer`]. Several steps may be active at once.
//! - **Commands.** Any player may skip a step, skip the whole guide or
//!   reopen it with a [`GuideCommand`]. The guide is shared by everyone in
//!   the game.
//! - **Messages.** When a step is done the server sends every client a
//!   [`GuideStepCompleted`], for the client to celebrate.
//!
//! The `guide` crate registers these with replicon and owns the rules.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::coords::TilePos;
use crate::economy::{GoodKind, Money};
use crate::jobs::StaffRole;
use crate::profile::Objective;

// ---------------------------------------------------------------------------
// Data: `assets/data/guide.ron`

/// `assets/data/guide.ron`: the chapters in order, and every step.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GuideDefs {
    pub chapters: Vec<ChapterDef>,
    /// In display order. A step's chapter must be listed in `chapters`.
    pub steps: Vec<StepDef>,
}

impl GuideDefs {
    pub fn step(&self, id: &str) -> Option<&StepDef> {
        self.steps.iter().find(|s| s.id == id)
    }

    pub fn chapter(&self, id: &str) -> Option<&ChapterDef> {
        self.chapters.iter().find(|c| c.id == id)
    }

    /// Position of a chapter in `chapters`.
    pub fn chapter_index(&self, id: &str) -> Option<usize> {
        self.chapters.iter().position(|c| c.id == id)
    }
}

/// A chapter: a few related steps, active together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChapterDef {
    pub id: String,
    /// "Keep the lights on".
    pub title: String,
}

/// One step of the guide.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepDef {
    /// Stable id, used in commands and save files.
    pub id: String,
    /// Chapter id. A chapter's steps open when every step of the chapters
    /// before it is done or skipped.
    pub chapter: String,
    /// "Get the fuel flowing".
    pub title: String,
    /// One or two sentences saying what to click.
    pub hint: String,
    /// When it is done. Checked on the server while the step is active.
    pub condition: GuideCondition,
    /// Steps that must be done or skipped first, by id, in this chapter or
    /// an earlier one.
    #[serde(default)]
    pub requires: Vec<String>,
    /// Once its chapter and prerequisites allow, the step waits until this
    /// holds before it becomes active: "once ships are being turned away".
    #[serde(default)]
    pub when: Option<GuideCondition>,
    /// Credits paid when it is done. A skipped step pays nothing.
    #[serde(default)]
    pub reward: Money,
    #[serde(default)]
    pub pointer: PointerDef,
    /// The scenarios it belongs to, by id in `scenarios.ron`. Empty: every
    /// scenario. In any other scenario the step is skipped automatically
    /// and left out of [`GuideState`].
    #[serde(default)]
    pub scenarios: Vec<String>,
}

impl StepDef {
    /// Whether the step is part of the guide in this scenario.
    pub fn offered_in(&self, scenario: &str) -> bool {
        self.scenarios.is_empty() || self.scenarios.iter().any(|s| s == scenario)
    }
}

/// When a step is done. Written in RON as, for example,
/// `Stocked(kind: Fuel, units: 600)`, `Reachable("drink_cabinet")`,
/// `Objective(Installed(object: "research_bench", count: 1))` or
/// `All([StaffRole(role: Technician, count: 1), NothingBroken])`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GuideCondition {
    /// A port-class objective, judged exactly as the port panel judges it:
    /// ships served, reputation, appeal, pads, staff, takings, an object
    /// built, research completed, working rooms.
    Objective(Objective),
    /// Some stock slot of a good of `kind` has at least `units` on the
    /// shelf. Orders on their way do not count until they arrive.
    Stocked { kind: GoodKind, units: u32 },
    /// Every stock slot of a good of `kind` has auto-restock on, and there
    /// is at least one.
    AutoRestock(GoodKind),
    /// Every stock slot of a good of `kind` is priced at or below `factor`
    /// times the good's fair price, and there is at least one.
    PricedAtMost { kind: GoodKind, factor: f32 },
    /// At least `units` of goods of `kind` sold since the game began.
    Sold { kind: GoodKind, units: u32 },
    /// At least `count` staff of `role` on the payroll.
    StaffRole { role: StaffRole, count: u32 },
    /// No object is out of order.
    NothingBroken,
    /// The cleanliness rating, 0 to 100, is at least this.
    Cleanliness(u8),
    /// Customers can walk to every object of this id (an id in
    /// `objects.ron`), and there is at least one.
    Reachable(String),
    /// No object of this id is left standing: rubble hauled away.
    Cleared(String),
    /// The sign on the door says open (`PortSettings::open`).
    PortOpen,
    /// Research is under way: a bench stands, funding is not off and paid
    /// for, and a project is active.
    ResearchFunded,
    /// The port has reached this class, by id in `port_classes.ron`.
    Class(String),
    /// At least this many ships found every pad taken: they circled for one
    /// or were turned away.
    ShipsWaiting(u32),
    /// At least this many ships circled until they gave up and went
    /// elsewhere.
    ShipsTurnedAway(u32),
    /// Yesterday's operating profit was at least this.
    DayProfit(Money),
    /// The step has been active this many ticks: for a step that only asks
    /// the player to look at something.
    ActiveFor(u64),
    /// Every one of these holds.
    All(Vec<GuideCondition>),
    /// Any one of these holds.
    Any(Vec<GuideCondition>),
}

/// Which placed object a pointer means. The server picks the first match
/// by where objects stand (level, row, column), so every client is shown
/// the same one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ObjectSelector {
    /// An object of this id.
    Of(String),
    /// An object of this id that customers can walk to.
    Reachable(String),
    /// An object of this id that customers cannot walk to.
    Unreachable(String),
    /// An object that is out of order.
    Broken,
    /// An object with a stock slot of a good of this kind.
    Stocking(GoodKind),
}

impl ObjectSelector {
    /// The object id it names, if it names one.
    pub fn object(&self) -> Option<&str> {
        match self {
            ObjectSelector::Of(id)
            | ObjectSelector::Reachable(id)
            | ObjectSelector::Unreachable(id) => Some(id),
            ObjectSelector::Broken | ObjectSelector::Stocking(_) => None,
        }
    }
}

/// What a step points at, as written in `guide.ron`. The server resolves
/// it to a [`GuidePointer`] each time it publishes the guide.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum PointerDef {
    #[default]
    Nothing,
    /// A placed object. Falls back to [`GuidePointer::ObjectKind`] when the
    /// selector names an id and nothing matches, otherwise to nothing.
    Object(ObjectSelector),
    /// Any object of this id.
    ObjectKind(String),
    Panel(HudPanel),
    BuildTool(BuildTool),
    /// A control in the inspector, of the selected object if any.
    Inspector {
        control: InspectorControl,
        #[serde(default)]
        object: Option<ObjectSelector>,
    },
}

// ---------------------------------------------------------------------------
// Pointers

/// A panel of the HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HudPanel {
    /// Hiring and the roster.
    Staff,
    /// Funding and projects.
    Research,
    /// The books.
    Ledger,
    /// Room designation and the rooms list.
    Rooms,
    /// Port class, reputation and the next class's objectives.
    Port,
    /// The overlays, such as cleanliness.
    Overlay,
    /// The open/closed sign hanging from the top of the screen.
    Sign,
}

/// A build tool, with what it builds where that matters.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuildTool {
    Floor,
    Wall,
    /// The object tool with this object (an id in `objects.ron`) chosen.
    Object(String),
    /// The room tool with this room type (an id in `rooms.ron`) chosen.
    Room(String),
    /// Bulldozing.
    Bulldoze,
}

/// A control in the object inspector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InspectorControl {
    /// A stock slot's price.
    Price,
    /// A stock slot's auto-restock switch.
    AutoRestock,
    /// A stock slot's "restock now" button.
    RestockNow,
    /// The port's landing fee.
    LandingFee,
}

/// What the client should draw attention to for a step. Resolved by the
/// server from the step's [`PointerDef`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum GuidePointer {
    #[default]
    Nothing,
    /// The placed object covering this tile (the tile carries the level).
    Object {
        tile: TilePos,
    },
    /// Any object of this id in `objects.ron`: every drink cabinet.
    ObjectKind {
        object: String,
    },
    Panel(HudPanel),
    BuildTool(BuildTool),
    /// A control in the inspector. `object` is a tile of the object to
    /// select first, when the control belongs to one.
    Inspector {
        control: InspectorControl,
        object: Option<TilePos>,
    },
}

// ---------------------------------------------------------------------------
// Replicated state

/// Where a step stands. A done step stays done.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum StepState {
    /// Waiting for its chapter, its prerequisites or its `when`.
    #[default]
    Locked,
    /// Shown as a goal now. Several may be active at once.
    Active,
    /// Done, and its reward paid.
    Done,
    /// Skipped by a player. Pays nothing; reopening the guide brings it
    /// back, still paying nothing.
    Skipped,
}

/// Progress on a countable condition: `current` of `target`. For a step
/// made of several parts, the parts done of all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StepProgress {
    pub current: f32,
    pub target: f32,
}

impl StepProgress {
    /// Progress from 0 to 1, for bars.
    pub fn fraction(&self) -> f32 {
        if self.target <= 0.0 {
            1.0
        } else {
            (self.current / self.target).clamp(0.0, 1.0)
        }
    }
}

/// One step as the client shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuideStep {
    pub id: String,
    /// Chapter id, one of [`GuideState::chapters`].
    pub chapter: String,
    pub title: String,
    pub hint: String,
    pub state: StepState,
    /// Where the condition stands, when it is countable. Kept up to date
    /// while the step is active.
    pub progress: Option<StepProgress>,
    /// What being done pays now: the step's reward, or nothing once it has
    /// been skipped.
    pub reward: Money,
    pub pointer: GuidePointer,
}

/// A chapter as the client shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuideChapter {
    pub id: String,
    pub title: String,
}

/// The guide. A replicated resource owned by the server, present when the
/// game has a guide, refreshed about once a second of game time and at once
/// after a command.
///
/// Lists only the steps that belong to this game's scenario, in order;
/// steps written for other scenarios are skipped automatically and never
/// appear.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GuideState {
    /// Chapters with at least one step, in order.
    pub chapters: Vec<GuideChapter>,
    pub steps: Vec<GuideStep>,
    /// A player skipped the whole guide. Reopening clears it.
    pub dismissed: bool,
    /// Every step is done or skipped: the guide has retired and the port's
    /// class objectives take over.
    pub finished: bool,
}

impl GuideState {
    pub fn step(&self, id: &str) -> Option<&GuideStep> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// The steps active now, in order.
    pub fn active(&self) -> impl Iterator<Item = &GuideStep> {
        self.steps.iter().filter(|s| s.state == StepState::Active)
    }

    /// The chapter of the first active step, if any.
    pub fn current_chapter(&self) -> Option<&GuideChapter> {
        let id = &self.active().next()?.chapter;
        self.chapters.iter().find(|c| &c.id == id)
    }
}

/// A client's request about the guide. Any player may send it; the guide
/// is shared.
///
/// Registered as a replicon client message by the `guide` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum GuideCommand {
    /// Skip one step that is not done. It pays nothing.
    SkipStep(String),
    /// Skip every step not done, and hide the guide.
    SkipGuide,
    /// Bring the guide back: every skipped step is open again (and still
    /// pays nothing), and the guide is no longer dismissed.
    Reopen,
}

/// Sent to every client when a step is done, for the client to celebrate.
/// The new state is already in [`GuideState`]; the reward is already in
/// the wallet and booked in the ledger under `rewards`.
///
/// Registered as a replicon server message by the `guide` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GuideStepCompleted {
    pub step: String,
    pub title: String,
    pub reward: Money,
}
