use protocol::economy::{GoodKind, LedgerPeriod, PortSettings, StockSlot};
use protocol::guide::{
    BuildTool, ChapterDef, GuideCondition, GuideDefs, HudPanel, InspectorControl, ObjectSelector,
    PointerDef, StepDef,
};
use protocol::jobs::StaffRole;
use protocol::peons::{RosterEntry, StaffId, StaffState};
use protocol::profile::{ClassRank, Objective, PortStats};
use protocol::research::Funding;

use super::*;

fn repository_data() -> GameData {
    let root = content::find_assets_root().expect("assets folder");
    content::load_game_data(&root).expect("valid data")
}

/// The repository's data, which has the goods, objects and classes the
/// conditions name.
fn data() -> GameData {
    repository_data()
}

fn slot(good: &str, units: u32, price: Money, auto: bool) -> StockSlot {
    StockSlot {
        good: good.into(),
        units,
        capacity: 12,
        price,
        auto_restock: auto,
        incoming: 0,
        due: None,
        cannot_afford: false,
        next_good: None,
    }
}

fn object(def: &str, x: i32, stock: Option<Stock>, broken: bool, reachable: bool) -> ObjectFact {
    ObjectFact {
        def: def.into(),
        origin: TilePos::new(x, 0, 0),
        stock,
        broken,
        reachable,
    }
}

/// Everything a condition can read, all of it plain and empty.
struct World {
    data: GameData,
    profile: PortProfile,
    research: ResearchState,
    ledger: Ledger,
    traffic: Traffic,
    cleanliness: Cleanliness,
    roster: StaffRoster,
    settings: PortSettings,
    objects: Vec<ObjectFact>,
    now: u64,
}

impl World {
    fn new() -> Self {
        Self {
            data: data(),
            profile: PortProfile::default(),
            research: ResearchState::default(),
            ledger: Ledger {
                day: 1,
                ..default()
            },
            traffic: Traffic::default(),
            cleanliness: Cleanliness::default(),
            roster: StaffRoster::default(),
            settings: PortSettings::default(),
            objects: Vec::new(),
            now: 0,
        }
    }

    fn facts(&self) -> Facts<'_> {
        Facts {
            data: &self.data,
            now: self.now,
            profile: Some(&self.profile),
            research: Some(&self.research),
            ledger: Some(&self.ledger),
            traffic: Some(&self.traffic),
            cleanliness: Some(&self.cleanliness),
            roster: Some(&self.roster),
            settings: Some(&self.settings),
            objects: &self.objects,
        }
    }

    fn met(&self, condition: &GuideCondition) -> bool {
        rules::judge(condition, &self.facts(), Some(0)).met
    }
}

fn hire(world: &mut World, role: StaffRole) {
    let id = StaffId(world.roster.staff.len() as u32 + 1);
    world.roster.staff.push(RosterEntry {
        id,
        name: "Test".into(),
        species: "axolotl".into(),
        role,
        state: StaffState::Idle,
        job: None,
        wage: Money::credits(100),
        fatigue: 0,
        room: None,
    });
}

#[test]
fn repository_guide_is_sound() {
    let data = repository_data();
    rules::validate(&data).expect("guide.ron is valid");
    // Both scenarios get a guide with every chapter.
    for scenario in ["empty", "inherited_station"] {
        let guide = Guide::new(&data, scenario);
        let state = guide.snapshot(&data);
        assert_eq!(
            state.chapters.len(),
            data.guide.chapters.len(),
            "{scenario}"
        );
        assert!(
            state.steps.len() >= 10,
            "{scenario}: {} steps",
            state.steps.len()
        );
    }
}

#[test]
fn objective_conditions_use_the_profile() {
    let mut w = World::new();
    let served = GuideCondition::Objective(Objective::ShipsServed(3));
    assert!(!w.met(&served));
    let judged = rules::judge(&served, &w.facts(), None);
    assert_eq!(
        judged.progress,
        Some(StepProgress {
            current: 0.0,
            target: 3.0
        })
    );
    w.profile.stats = PortStats {
        ships_served: 3,
        ..default()
    };
    assert!(w.met(&served));
    let bench = GuideCondition::Objective(Objective::Installed {
        object: "research_bench".into(),
        count: 1,
    });
    assert!(!w.met(&bench));
    w.profile.stats.objects.insert("research_bench".into(), 1);
    assert!(w.met(&bench));
    let project = GuideCondition::Objective(Objective::ResearchCount(1));
    assert!(!w.met(&project));
    w.research.completed.push("help_wanted".into());
    assert!(w.met(&project));
}

#[test]
fn stock_conditions() {
    let mut w = World::new();
    let fuel = Money::hundredths(135);
    let tank = |units, auto| {
        Some(Stock {
            slots: vec![StockSlot {
                capacity: 1500,
                ..slot("hyperdiesel", units, fuel, auto)
            }],
        })
    };
    let stocked = GuideCondition::Stocked {
        kind: GoodKind::Fuel,
        units: 600,
    };
    let auto = GuideCondition::AutoRestock(GoodKind::Fuel);
    // Nothing sells fuel: neither holds.
    assert!(!w.met(&stocked) && !w.met(&auto));
    w.objects = vec![object("fuel_tank", 0, tank(60, false), false, true)];
    assert!(!w.met(&stocked) && !w.met(&auto));
    let judged = rules::judge(&stocked, &w.facts(), None);
    assert_eq!(judged.progress.unwrap().current, 60.0);
    w.objects = vec![object("fuel_tank", 0, tank(1500, true), false, true)];
    assert!(w.met(&stocked) && w.met(&auto));

    // Prices: every drink at most 1.2 x fair.
    let fair = |good: &str| w.data.good(good).unwrap().fair_price;
    let dear = Some(Stock {
        slots: vec![
            slot("sludge_fizz", 5, fair("sludge_fizz").scaled(2.0), true),
            slot("brine_shake", 5, fair("brine_shake").scaled(1.0), true),
        ],
    });
    let priced = GuideCondition::PricedAtMost {
        kind: GoodKind::Drink,
        factor: 1.2,
    };
    assert!(!w.met(&priced), "no drinks at all");
    w.objects
        .push(object("drink_cabinet", 1, dear, false, true));
    let judged = rules::judge(&priced, &w.facts(), None);
    assert!(!judged.met);
    assert_eq!(
        judged.progress,
        Some(StepProgress {
            current: 1.0,
            target: 2.0
        })
    );
    let cheap = Some(Stock {
        slots: vec![
            slot("sludge_fizz", 5, fair("sludge_fizz").scaled(1.2), true),
            slot("brine_shake", 5, fair("brine_shake").scaled(0.9), true),
        ],
    });
    w.objects[1].stock = cheap;
    assert!(w.met(&priced));
}

#[test]
fn sales_staff_and_breakdowns() {
    let mut w = World::new();
    let sold = GuideCondition::Sold {
        kind: GoodKind::Drink,
        units: 3,
    };
    assert!(!w.met(&sold));
    let mut period = LedgerPeriod::default();
    period.good_mut("sludge_fizz").units_sold = 2;
    period.good_mut("grub_roll").units_sold = 9;
    w.ledger.all_time = period;
    assert!(!w.met(&sold), "food does not count as drink");
    w.ledger.all_time.good_mut("brine_shake").units_sold = 1;
    assert!(w.met(&sold));

    let janitor = GuideCondition::StaffRole {
        role: StaffRole::Janitor,
        count: 1,
    };
    assert!(!w.met(&janitor));
    hire(&mut w, StaffRole::Technician);
    assert!(!w.met(&janitor));
    hire(&mut w, StaffRole::Janitor);
    assert!(w.met(&janitor));

    let fine = GuideCondition::NothingBroken;
    assert!(w.met(&fine), "nothing to break");
    w.objects = vec![object("food_cabinet", 0, None, true, true)];
    assert!(!w.met(&fine));
    w.objects[0].broken = false;
    assert!(w.met(&fine));
}

#[test]
fn cleanliness_reach_and_research() {
    let mut w = World::new();
    let clean = GuideCondition::Cleanliness(70);
    w.cleanliness.rating = 52;
    let judged = rules::judge(&clean, &w.facts(), None);
    assert!(!judged.met);
    assert_eq!(
        judged.progress,
        Some(StepProgress {
            current: 52.0,
            target: 70.0
        })
    );
    w.cleanliness.rating = 70;
    assert!(w.met(&clean));

    let reach = GuideCondition::Reachable("drink_cabinet".into());
    assert!(!w.met(&reach), "no cabinet at all");
    w.objects = vec![
        object("drink_cabinet", 0, None, false, true),
        object("drink_cabinet", 5, None, false, false),
    ];
    let judged = rules::judge(&reach, &w.facts(), None);
    assert!(!judged.met);
    assert_eq!(
        judged.progress,
        Some(StepProgress {
            current: 1.0,
            target: 2.0
        })
    );
    w.objects[1].reachable = true;
    assert!(w.met(&reach));

    let cleared = GuideCondition::Cleared("drink_cabinet".into());
    assert!(!w.met(&cleared), "two cabinets still stand");
    w.objects.clear();
    assert!(w.met(&cleared));

    let open = GuideCondition::PortOpen;
    assert!(w.met(&open), "a port is open unless the sign is turned");
    w.settings.open = false;
    assert!(!w.met(&open));
    w.settings.open = true;

    let funded = GuideCondition::ResearchFunded;
    assert!(!w.met(&funded));
    w.research.benches = 1;
    w.research.funding = Funding::Normal;
    assert!(!w.met(&funded), "no project chosen");
    w.research.active = Some("help_wanted".into());
    assert!(w.met(&funded));
    w.research.funding = Funding::Off;
    assert!(!w.met(&funded));
    w.research.funding = Funding::Low;
    w.research.unpaid = true;
    assert!(!w.met(&funded), "the last payment failed");
}

#[test]
fn class_traffic_profit_time_and_combinations() {
    let mut w = World::new();
    let truck_stop = GuideCondition::Class("truck_stop".into());
    assert!(!w.met(&truck_stop));
    w.profile.class = ClassRank(1);
    assert!(w.met(&truck_stop));
    assert!(w.met(&GuideCondition::Class("gas_station".into())));

    let waiting = GuideCondition::ShipsWaiting(2);
    w.traffic.held = 1;
    assert!(!w.met(&waiting));
    w.traffic.turned_away = 1;
    assert!(w.met(&waiting));

    let profit = GuideCondition::DayProfit(Money::credits(100));
    w.ledger.today.landing_fees = Money::credits(500);
    assert!(!w.met(&profit), "no finished day yet");
    w.ledger.day = 2;
    w.ledger.yesterday.landing_fees = Money::credits(80);
    assert!(!w.met(&profit));
    w.ledger.yesterday.landing_fees = Money::credits(120);
    assert!(w.met(&profit));

    let timer = GuideCondition::ActiveFor(300);
    w.now = 250;
    assert!(!rules::judge(&timer, &w.facts(), Some(0)).met);
    assert!(!rules::judge(&timer, &w.facts(), None).met, "never active");
    w.now = 300;
    assert!(rules::judge(&timer, &w.facts(), Some(0)).met);

    let all = GuideCondition::All(vec![truck_stop.clone(), GuideCondition::Cleanliness(101)]);
    let judged = rules::judge(&all, &w.facts(), None);
    assert!(!judged.met);
    assert_eq!(
        judged.progress,
        Some(StepProgress {
            current: 1.0,
            target: 2.0
        })
    );
    let any = GuideCondition::Any(vec![truck_stop, GuideCondition::Cleanliness(101)]);
    assert!(w.met(&any));
}

#[test]
fn pointers_resolve_to_objects() {
    let mut w = World::new();
    w.objects = vec![
        object("drink_cabinet", 0, None, false, false),
        object("drink_cabinet", 4, None, false, true),
        object("food_cabinet", 8, None, true, true),
    ];
    let facts = w.facts();
    let at = |x| GuidePointer::Object {
        tile: TilePos::new(x, 0, 0),
    };
    let pointer = |def: PointerDef| rules::resolve(&def, &facts);
    assert_eq!(
        pointer(PointerDef::Object(ObjectSelector::Unreachable(
            "drink_cabinet".into()
        ))),
        at(0)
    );
    assert_eq!(
        pointer(PointerDef::Object(ObjectSelector::Reachable(
            "drink_cabinet".into()
        ))),
        at(4)
    );
    assert_eq!(pointer(PointerDef::Object(ObjectSelector::Broken)), at(8));
    // Nothing matches: any object of the id, or nothing.
    assert_eq!(
        pointer(PointerDef::Object(ObjectSelector::Of("fuel_tank".into()))),
        GuidePointer::ObjectKind {
            object: "fuel_tank".into()
        }
    );
    assert_eq!(
        pointer(PointerDef::Object(ObjectSelector::Stocking(GoodKind::Fuel))),
        GuidePointer::Nothing
    );
    assert_eq!(
        pointer(PointerDef::Inspector {
            control: InspectorControl::Price,
            object: Some(ObjectSelector::Reachable("drink_cabinet".into())),
        }),
        GuidePointer::Inspector {
            control: InspectorControl::Price,
            object: Some(TilePos::new(4, 0, 0)),
        }
    );
    assert_eq!(
        pointer(PointerDef::Panel(HudPanel::Staff)),
        GuidePointer::Panel(HudPanel::Staff)
    );
    w.objects.clear();
}

// ---------------------------------------------------------------------------
// The guide's own rules, on a small guide

fn step(id: &str, chapter: &str, condition: GuideCondition) -> StepDef {
    StepDef {
        id: id.into(),
        chapter: chapter.into(),
        title: format!("Title {id}"),
        hint: format!("Hint {id}"),
        condition,
        requires: Vec::new(),
        when: None,
        reward: Money::credits(10),
        pointer: PointerDef::Nothing,
        scenarios: Vec::new(),
    }
}

fn small_guide(world: &mut World) {
    let janitor = GuideCondition::StaffRole {
        role: StaffRole::Janitor,
        count: 1,
    };
    let clean = GuideCondition::Cleanliness(80);
    let funded = GuideCondition::ResearchFunded;
    let mut second = step("b", "one", clean);
    second.requires = vec!["a".into()];
    let mut tagged = step("only_inherited", "one", GuideCondition::NothingBroken);
    tagged.scenarios = vec!["inherited_station".into()];
    let mut gated = step("d", "two", GuideCondition::NothingBroken);
    gated.when = Some(GuideCondition::ShipsWaiting(1));
    world.data.guide = GuideDefs {
        chapters: vec![
            ChapterDef {
                id: "one".into(),
                title: "One".into(),
            },
            ChapterDef {
                id: "two".into(),
                title: "Two".into(),
            },
        ],
        steps: vec![
            step("a", "one", janitor),
            second,
            tagged,
            step("c", "two", funded),
            gated,
        ],
    };
}

fn state_of(guide: &Guide, id: &str) -> StepState {
    guide.step(id).map(|s| s.state).unwrap()
}

#[test]
fn chapters_open_in_order_and_steps_finish_at_once_when_already_true() {
    let mut w = World::new();
    small_guide(&mut w);
    w.cleanliness.rating = 90;
    let mut guide = Guide::new(&w.data, "empty");
    assert!(
        guide.step("only_inherited").is_none(),
        "tagged for another scenario"
    );
    let snapshot = guide.snapshot(&w.data);
    assert_eq!(snapshot.steps.len(), 4);
    assert!(snapshot.step("only_inherited").is_none());

    guide.advance(&w.data.clone(), &w.facts());
    assert_eq!(state_of(&guide, "a"), StepState::Active);
    assert_eq!(state_of(&guide, "b"), StepState::Locked, "needs a first");
    assert_eq!(
        state_of(&guide, "c"),
        StepState::Locked,
        "chapter two waits"
    );

    // Hiring finishes a; b is already true and is done in the same update.
    hire(&mut w, StaffRole::Janitor);
    let data = w.data.clone();
    guide.advance(&data, &w.facts());
    assert_eq!(state_of(&guide, "a"), StepState::Done);
    assert_eq!(state_of(&guide, "b"), StepState::Done);
    assert_eq!(
        state_of(&guide, "c"),
        StepState::Active,
        "chapter two opens"
    );
    assert_eq!(
        state_of(&guide, "d"),
        StepState::Locked,
        "waits for its `when`"
    );
    let paid: Vec<&str> = guide.unpaid.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(paid, ["a", "b"]);
    let announced: Vec<String> = guide.announce.iter().map(|m| m.step.clone()).collect();
    assert_eq!(announced, ["a", "b"]);

    // Done is permanent, even if the condition stops holding.
    w.roster.staff.clear();
    w.cleanliness.rating = 10;
    guide.advance(&data, &w.facts());
    assert_eq!(state_of(&guide, "a"), StepState::Done);

    w.traffic.held = 1;
    guide.advance(&data, &w.facts());
    assert_eq!(
        state_of(&guide, "d"),
        StepState::Done,
        "opened and already true"
    );
    assert!(!guide.finished());
    w.research = ResearchState {
        benches: 1,
        funding: Funding::Normal,
        active: Some("help_wanted".into()),
        ..default()
    };
    guide.advance(&data, &w.facts());
    assert!(guide.finished());
    assert!(guide.snapshot(&data).finished);
    // Each reward once.
    assert_eq!(guide.unpaid.len(), 4);
}

#[test]
fn skipping_and_reopening() {
    let mut w = World::new();
    small_guide(&mut w);
    w.cleanliness.rating = 10;
    let data = w.data.clone();
    let mut guide = Guide::new(&data, "empty");
    guide.advance(&data, &w.facts());
    assert_eq!(state_of(&guide, "a"), StepState::Active);

    // Skip a: b may open.
    guide.apply(&GuideCommand::SkipStep("a".into())).unwrap();
    assert_eq!(state_of(&guide, "a"), StepState::Skipped);
    assert_eq!(guide.snapshot(&data).step("a").unwrap().reward, Money::ZERO);
    guide.advance(&data, &w.facts());
    assert_eq!(state_of(&guide, "b"), StepState::Active);
    assert!(guide.apply(&GuideCommand::SkipStep("nope".into())).is_err());

    // Skip the lot.
    guide.apply(&GuideCommand::SkipGuide).unwrap();
    let state = guide.snapshot(&data);
    assert!(state.dismissed && state.finished);
    assert!(state.steps.iter().all(|s| s.state == StepState::Skipped));
    hire(&mut w, StaffRole::Janitor);
    guide.advance(&data, &w.facts());
    assert!(guide.unpaid.is_empty(), "a dismissed guide pays nothing");

    // Reopen: everything comes back; a, already true, is done at once and
    // pays nothing because it was skipped.
    guide.apply(&GuideCommand::Reopen).unwrap();
    assert!(!guide.snapshot(&data).dismissed);
    guide.advance(&data, &w.facts());
    assert_eq!(state_of(&guide, "a"), StepState::Done);
    assert!(guide.unpaid.is_empty());
    assert_eq!(guide.announce.last().unwrap().reward, Money::ZERO);
    // Done cannot be skipped.
    assert!(guide.apply(&GuideCommand::SkipStep("a".into())).is_err());
}

#[test]
fn bad_guides_fail_validation() {
    let base = || {
        let mut w = World::new();
        small_guide(&mut w);
        w.data
    };
    let fails = |mut edit: Box<dyn FnMut(&mut GameData)>, says: &str| {
        let mut data = base();
        edit(&mut data);
        let err = rules::validate(&data).expect_err(says);
        assert!(err.contains(says), "{err:?} should say {says:?}");
    };
    assert!(rules::validate(&base()).is_ok());
    fails(
        Box::new(|d| d.guide.steps[1].requires = vec!["ghost".into()]),
        "unknown step `ghost`",
    );
    fails(
        Box::new(|d| d.guide.steps[0].requires = vec!["c".into()]),
        "later chapter",
    );
    fails(
        Box::new(|d| {
            d.guide.steps[0].requires = vec!["b".into()];
        }),
        "requires itself",
    );
    fails(
        Box::new(|d| d.guide.steps[0].chapter = "zero".into()),
        "unknown chapter `zero`",
    );
    fails(
        Box::new(|d| d.guide.steps[0].condition = GuideCondition::Reachable("teapot".into())),
        "unknown object `teapot`",
    );
    fails(
        Box::new(|d| d.guide.steps[0].condition = GuideCondition::Class("moon_base".into())),
        "unknown port class `moon_base`",
    );
    fails(
        Box::new(|d| {
            d.guide.steps[0].condition = GuideCondition::Objective(Objective::WorkingRooms {
                kind: "ballroom".into(),
                count: 1,
            })
        }),
        "unknown room type `ballroom`",
    );
    fails(
        Box::new(|d| d.guide.steps[0].scenarios = vec!["mars".into()]),
        "unknown scenario `mars`",
    );
    fails(
        Box::new(|d| {
            d.guide.steps[0].pointer = PointerDef::BuildTool(BuildTool::Object("x".into()))
        }),
        "unknown object `x`",
    );
    fails(
        Box::new(|d| d.guide.steps[0].condition = GuideCondition::All(Vec::new())),
        "at least one condition",
    );
    fails(
        Box::new(|d| {
            let dup = d.guide.steps[0].clone();
            d.guide.steps.push(dup);
        }),
        "duplicate step id `a`",
    );
}
