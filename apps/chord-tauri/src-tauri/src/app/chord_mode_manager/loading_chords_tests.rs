//! While packages register their handlers, a chord does what it does once all have, or nothing.
use super::*;
use crate::app::chord_package_manager::chords_file_app_id;
use crate::app::chord_package_manager::loading_tests::{Phases, checkout, fixture, matching};
use crate::models::ChordTrigger;
use std::collections::BTreeSet;
use std::path::Path;

const INPUT: &[ChordEventTrigger] = &[ChordEventTrigger::Input];
const PRESS: &[ChordEventTrigger] = &[ChordEventTrigger::Keydown, ChordEventTrigger::Keypress];

/// Same rank, scope and keys as real chords, but with typing callbacks, mixed actions and
/// fallbacks, which the published packages barely use.
const TYPING: &str = r#"
[on.run]
file = "run.js"
[on.typing]
file = "run.js"
[chords]
'/(.+)' = { name = "Launcher", '@input:run' = ["$1"], fallback = true }
'/w' = { name = "Watches typing", '@init:typing' = [], '@keydown:typing' = [] }
'/m' = { name = "Mixed", shortcut = "cmd+m", '@keyup:typing' = [] }
'/s' = { name = "Shell", shell = "true" }
"#;
const PLAIN: &str = r#"
[chords]
'/(.+)' = { name = "Plain launcher", shell = "true", fallback = true }
'/w' = { name = "Plain W", shell = "true" }
'/m' = { name = "Plain M", shell = "true" }
'/r' = { name = "Plain R", shell = "true" }
"#;

fn dispatch(
    packages: &[Arc<ChordPackage>],
    event: &ChordInputEvent,
    triggers: &[ChordEventTrigger],
    picker: bool,
) -> (bool, String, Option<String>) {
    let dispatch = ChordSequence::default()
        .dispatch_command(event.clone(), triggers, None, |event| {
            matching(packages, event, picker)
        })
        .unwrap();
    let runs = !dispatch.tasks.is_empty()
        || dispatch.plan.is_some()
        || dispatch.meta_command.is_some()
        || dispatch.input_event.is_some();
    let mut what = String::new();
    if runs {
        what = format!(
            "{:?} {:?} {:?} {:?} {:?}",
            dispatch.tasks,
            dispatch.plan,
            dispatch.meta_command,
            dispatch.input_event,
            dispatch.description
        );
        // Scope IDs are random.
        let mut scopes: Vec<_> = dispatch.tasks.iter().collect();
        scopes.extend(dispatch.plan.iter().flat_map(|plan| &plan.steps));
        for task in scopes {
            if let ChordTaskAction::Handler(action) = &task.action {
                if let Some(id) = &action.sequence_id {
                    what = what.replace(id, "scope");
                }
            }
        }
    }
    (runs, what, dispatch.error)
}

#[derive(Default, Debug)]
struct Tally {
    same: usize,
    refused: usize,
    nothing: usize,
}

fn compare(
    tally: &mut Tally,
    now: &[Arc<ChordPackage>],
    done: &[Arc<ChordPackage>],
    event: &ChordInputEvent,
    picker: bool,
) {
    for triggers in [INPUT, PRESS, &[ChordEventTrigger::Keyup]] {
        let (runs, what, error) = dispatch(now, event, triggers, picker);
        let (final_runs, final_what, _) = dispatch(done, event, triggers, picker);
        if runs {
            assert_eq!(what, final_what, "{event:?} {triggers:?} picker {picker}");
        }
        if triggers == INPUT {
            match (runs, final_runs) {
                (true, _) => tally.same += 1,
                (false, true) => {
                    assert_eq!(error.as_deref(), Some(STILL_LOADING), "{event:?}");
                    tally.refused += 1;
                }
                (false, false) => tally.nothing += 1,
            }
        }
    }
}

fn event(input: &str, app: Option<&str>) -> ChordInputEvent {
    ChordInputEvent {
        input: Key::parse_sequence(input).unwrap(),
        application_id: app.map(str::to_string),
        ..Default::default()
    }
}

/// Keys that a chord matches: its own, or its pattern with an example for each group.
fn sample(chord: &crate::models::Chord) -> Option<String> {
    let mut input = String::new();
    let mut rest = chord.raw_trigger.as_str();
    if matches!(chord.trigger, ChordTrigger::Pattern(_)) {
        while let Some(start) = rest.find('(') {
            input.push_str(&rest[..start]);
            rest = &rest[start..];
            let group = (1..=rest.len())
                .filter(|&end| rest.is_char_boundary(end))
                .find_map(|end| regex::Regex::new(&format!(r"\A(?:{})\z", &rest[..end])).ok())?;
            let examples = [
                "ab", "12", "1,2", "ab1", "1l", "1ab", "ab=cd", ".a", "a", "c.a", "f.a", "m.a",
                "s.a", "1", "a.b", "-1", "[a", "a,b", "/a", "1a", "A",
            ];
            let example = examples.into_iter().find(|text| group.is_match(text))?;
            input.push_str(example);
            // The group is the pattern without `\A(?:` and `)\z`.
            rest = &rest[group.as_str().len() - 8..];
        }
    }
    input.push_str(rest);
    // Only the core package matches inputs that start with zero.
    let matches =
        input.starts_with('0') || chord.trigger.matches(&Key::parse_sequence(&input).unwrap());
    matches.then_some(input)
}

/// A small generator, so a failure repeats.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

fn shuffled(packages: &[Phases], random: &mut Random) -> Vec<usize> {
    let mut order: Vec<_> = (0..packages.len()).collect();
    for index in (1..order.len()).rev() {
        order.swap(index, random.below(index + 1));
    }
    order
}

/// Compares every chord in the scopes that reach it, in `orders` package orders, with none,
/// some and all of the packages registered.
fn check(packages: &[Phases], orders: usize) -> [Tally; 3] {
    let mut by_app: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut global = BTreeSet::new();
    let mut without_example = BTreeSet::new();
    let mut sampled = |chord: &crate::models::Chord| {
        let input = sample(chord);
        if input.is_none() {
            without_example.insert(chord.raw_trigger.clone());
        }
        input
    };
    for package in packages {
        // The packages as published first: they also have the chords whose handler fails.
        for (pathslug, file) in &package.early.compiled_chords_files {
            if let Some(app_id) = chords_file_app_id(pathslug) {
                let inputs = by_app.entry(app_id).or_default();
                inputs.extend(file.chords.iter().filter_map(&mut sampled));
            }
        }
        global.extend(
            package
                .early
                .global_chords
                .iter()
                .filter_map(|r| sampled(&r.chord)),
        );
    }
    assert!(
        without_example.is_empty(),
        "add examples for {without_example:?}"
    );
    let picker_app = "com.apple.finder";
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut tallies = <[Tally; 3]>::default();
    for _ in 0..orders {
        let order = shuffled(packages, &mut random);
        let done: Vec<_> = order.iter().map(|&i| packages[i].done.clone()).collect();
        for (stage, tally) in tallies.iter_mut().enumerate() {
            let now: Vec<_> = order
                .iter()
                .map(|&index| match stage {
                    0 => packages[index].early.clone(),
                    1 if random.below(2) == 0 => packages[index].early.clone(),
                    _ => packages[index].done.clone(),
                })
                .collect();
            for (app, inputs) in &by_app {
                for input in inputs {
                    compare(tally, &now, &done, &event(input, Some(app)), false);
                    if app == picker_app {
                        compare(tally, &now, &done, &event(input, Some("dev.other")), true);
                    }
                }
                for input in &global {
                    compare(tally, &now, &done, &event(input, Some(app)), false);
                }
            }
            for input in &global {
                compare(tally, &now, &done, &event(input, None), false);
                compare(tally, &now, &done, &event(input, Some("dev.other")), true);
            }
        }
    }
    tallies
}

#[tokio::test]
async fn a_loading_chord_runs_whole_or_not_at_all() {
    let packages = [
        fixture("typing", TYPING).await,
        fixture("plain", PLAIN).await,
    ];
    assert!(packages[0].early.loading && !packages[1].early.loading);
    let [none, _, all] = check(&packages, 8);
    assert!(none.same > 0 && none.refused > 0, "{none:?}");
    assert_eq!(all.refused, 0);

    // With the launcher and the callbacks ranked first or last.
    for order in [[0, 1], [1, 0]] {
        let now = order.map(|index: usize| packages[index].early.clone());
        let run = |input: &str| dispatch(&now, &event(input, None), INPUT, false);
        let typing_first = order[0] == 0;
        assert!(run("/s").0, "shell chord of a loading package");
        assert!(
            run("/r").0,
            "a fallback that is loading doesn't hold up other chords"
        );
        assert!(!run("/w").0, "callbacks for typing would be missing");
        assert!(!run("/m").0, "its keyup callback would be missing");
        assert_eq!(run("/x").0, !typing_first, "the launcher that wins");
        assert_eq!(run("/w").2.as_deref(), Some(STILL_LOADING));
        let typed = dispatch(&now, &event("/w", None), PRESS, false);
        assert_eq!(typed, (false, String::new(), None), "typing shows no error");
        // Earlier and later steps of a sequence.
        for input in [r"01/s\n/w", r"01/w\n/s", "02/w"] {
            let (runs, _, error) = run(input);
            assert!(!runs && error.is_some(), "{input}");
        }
    }
}

/// Every chord of every published package, in every app's scope.
#[tokio::test]
#[ignore = "takes half a minute; needs the chords repository beside this one"]
async fn real_chords_do_the_same_or_nothing_while_loading() {
    let checkout_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../chords/@keychord");
    let mut packages = checkout(&checkout_dir).await;
    let count = packages.len();
    packages.push(fixture("typing", TYPING).await);
    packages.push(fixture("plain", PLAIN).await);
    let orders = std::env::var("CHORD_TEST_ORDERS").map_or(1, |orders| orders.parse().unwrap());
    let [none, some, all] = check(&packages, orders);
    println!("{count} packages; none registered {none:?}, half {some:?}, all {all:?}");
    assert!(none.same > 0 && some.same > none.same);
    assert_eq!(all.refused, 0);
}
