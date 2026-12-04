//! Model: the render receipt bag (`ReceiptStore`) against a reference model of per-instance
//! history rings. Random upserts, restarts through the persisted JSON and corrupt input,
//! checked after every step through `history` and `list`. The model round-trips in memory
//! (`to_json` / `load_json`): on disk each step queued behind other tests' `F_FULLFSYNC`
//! and the case ran past nextest's 10 s kill. The file path (temp + rename, missing /
//! corrupt file) is one story below. `PROPTEST_CASES` overrides the case count.

use std::collections::BTreeMap;
use std::fs;

use proptest::prelude::*;
use proptest::test_runner::Config;
use proptest_state_machine::{prop_state_machine, ReferenceStateMachine, StateMachineTest};
use tauri_plugin_widgets::receipt::{receipts_path, ReceiptStore, WidgetRenderReceipt};
use tauri_plugin_widgets::store::now_ms;

/// History ring capacity per instance the store promises.
const HISTORY_CAP: usize = 32;
const GROUPS: [&str; 2] = ["group.a", "group.b"];
const INSTANCES: [&str; 2] = ["1", "2"];

fn sample(group: &str, instance: &str, nonce: u64, ts: u64) -> WidgetRenderReceipt {
    WidgetRenderReceipt {
        widget_id: "weather".into(),
        group: group.into(),
        instance: instance.into(),
        nonce,
        size: Some("small".into()),
        theme: None,
        schema: 1,
        source: "prefs".into(),
        trigger: Some("timeline".into()),
        rendered: vec!["text".into()],
        skipped: vec![],
        ts,
    }
}

#[derive(Clone, Debug)]
enum Op {
    /// A renderer reports a paint (ts strictly increasing, so ordering is total).
    Upsert {
        group: usize,
        instance: usize,
        nonce: u64,
        ts: u64,
    },
    /// Persist, then load into a fresh store (app restart).
    SaveAndRestart,
    /// Corrupt or empty persisted JSON is ignored by load.
    LoadCorrupt,
}

/// (group, instance) → history of (nonce, ts), oldest first, capped.
#[derive(Clone, Debug, Default)]
struct Model {
    rings: BTreeMap<(usize, usize), Vec<(u64, u64)>>,
    next_ts: u64,
}

impl ReferenceStateMachine for Model {
    type State = Model;
    type Transition = Op;

    fn init_state() -> BoxedStrategy<Model> {
        Just(Model {
            next_ts: 1,
            ..Default::default()
        })
        .boxed()
    }

    fn transitions(state: &Model) -> BoxedStrategy<Op> {
        let ts = state.next_ts;
        prop_oneof![
            // Most upserts hit one placement, so its ring passes the cap of 32 within
            // ~55 steps (uniform over 4 placements needed ~150).
            10 => (prop_oneof![8 => Just((0, 0)), 3 => (0..GROUPS.len(), 0..INSTANCES.len())], 0u64..1000)
                .prop_map(move |((group, instance), nonce)| Op::Upsert { group, instance, nonce, ts }),
            1 => Just(Op::SaveAndRestart),
            1 => Just(Op::LoadCorrupt),
        ]
        .boxed()
    }

    fn apply(mut state: Model, op: &Op) -> Model {
        if let Op::Upsert {
            group,
            instance,
            nonce,
            ts,
        } = *op
        {
            let ring = state.rings.entry((group, instance)).or_default();
            ring.push((nonce, ts));
            if ring.len() > HISTORY_CAP {
                ring.remove(0);
            }
            state.next_ts = ts + 1;
        }
        state
    }
}

struct Sut {
    store: ReceiptStore,
}

struct ReceiptMachine;

impl StateMachineTest for ReceiptMachine {
    type SystemUnderTest = Sut;
    type Reference = Model;

    fn init_test(_: &Model) -> Sut {
        Sut {
            store: ReceiptStore::new(),
        }
    }

    fn apply(mut sut: Sut, _: &Model, op: Op) -> Sut {
        match op {
            Op::Upsert {
                group,
                instance,
                nonce,
                ts,
            } => sut
                .store
                .upsert(sample(GROUPS[group], INSTANCES[instance], nonce, ts)),
            Op::SaveAndRestart => {
                let json = sut.store.to_json().unwrap();
                let fresh = ReceiptStore::new();
                fresh.load_json(&json);
                sut.store = fresh;
            }
            Op::LoadCorrupt => {
                sut.store.load_json("{not json");
                sut.store.load_json("");
            }
        }
        sut
    }

    fn check_invariants(sut: &Sut, model: &Model) {
        for (g, group) in GROUPS.iter().enumerate() {
            // history: every kept paint of the group, oldest → newest.
            let mut want: Vec<(u64, u64)> = model
                .rings
                .iter()
                .filter(|((mg, _), _)| *mg == g)
                .flat_map(|(_, r)| r.iter().copied())
                .collect();
            want.sort_by_key(|&(_, ts)| ts);
            let got: Vec<(u64, u64)> = sut
                .store
                .history(group)
                .iter()
                .map(|r| (r.nonce, r.ts))
                .collect();
            assert_eq!(got, want, "history({group})");
            // list: latest paint per instance, newest first.
            let mut latest: Vec<(String, u64, u64)> = model
                .rings
                .iter()
                .filter(|((mg, _), _)| *mg == g)
                .filter_map(|((_, i), r)| {
                    r.last().map(|&(n, ts)| (INSTANCES[*i].to_string(), n, ts))
                })
                .collect();
            latest.sort_by_key(|&(_, _, ts)| std::cmp::Reverse(ts));
            let got: Vec<(String, u64, u64)> = sut
                .store
                .list(group)
                .into_iter()
                .map(|r| (r.instance, r.nonce, r.ts))
                .collect();
            assert_eq!(got, latest, "list({group})");
        }
        assert!(sut.store.list("group.none").is_empty());
    }
}

prop_state_machine! {
    #![proptest_config(Config {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(64),
        failure_persistence: None,
        ..Config::default()
    })]
    /// Receipt bag vs a model: per-instance rings capped at 32, `list` = latest per
    /// instance newest first, `history` = all oldest first, restart via disk keeps both,
    /// corrupt / missing files are ignored.
    #[test]
    fn receipt_store_follows_the_model(sequential 1..80 => ReceiptMachine);
}

/// Disk: `save_to_path` creates the missing `widgets/` dir, leaves no temp file and a
/// fresh store loads every receipt back; a corrupt or missing file is ignored.
#[test]
fn receipts_survive_a_restart_through_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = receipts_path(dir.path());
    let store = ReceiptStore::new();
    for ts in 1..=3 {
        store.upsert(sample("g", "1", ts, ts));
    }
    store.upsert(sample("h", "2", 9, 4));
    store.save_to_path(&path).unwrap();
    assert!(
        !path.with_extension("tmp").exists(),
        "temp file left behind"
    );

    let fresh = ReceiptStore::new();
    fresh.load_from_path(&path);
    assert_eq!(fresh.history("g"), store.history("g"));
    assert_eq!(fresh.history("h"), store.history("h"));

    let bad = dir.path().join("corrupt.json");
    fs::write(&bad, "{not json").unwrap();
    fresh.load_from_path(&bad);
    fresh.load_from_path(&dir.path().join("missing.json"));
    assert_eq!(fresh.history("g").len(), 3);
    assert_eq!(fresh.history("h").len(), 1);
}

/// Liveness: a receipt without `ts` is stamped with the time of the upsert →
/// `live_instances` keeps recent paints of that widget only (an old paint and another
/// widget are dropped); a receipt with `ts` keeps it.
#[test]
fn untimed_receipts_are_stamped_and_count_as_live() {
    let store = ReceiptStore::new();
    let before = now_ms();
    store.upsert(sample("g", "fresh", 1, 0));
    let after = now_ms();
    store.upsert(sample("g", "stale", 2, 1));
    let mut other = sample("g", "other", 3, 0);
    other.widget_id = "clock".into();
    store.upsert(other);
    let fresh = store
        .list("g")
        .into_iter()
        .find(|r| r.instance == "fresh")
        .unwrap();
    assert!((before..=after).contains(&fresh.ts), "ts {}", fresh.ts);
    // Max age just under the stale paint's (ts 1): the fresh one is far younger.
    let max_age = now_ms() - 2;
    assert_eq!(store.live_instances("g", "weather", max_age), ["fresh"]);
    assert_eq!(sample("g", "x", 0, 7).touch_ts().ts, 7);
}
