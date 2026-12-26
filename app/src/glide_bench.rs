use super::glide_tests::{Fake, Script, control, screen};
use super::{Outcome, Run, SHORTEN_PROMPT};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

#[derive(Serialize)]
struct Row {
    task: String,
    kind: String,
    wall_ms: u128,
    rounds: usize,
    steps: usize,
    model_calls: usize,
    success: bool,
}

fn paths(label: &str) -> (PathBuf, PathBuf, PathBuf) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("vouy-glide-bench-{label}-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&root).unwrap();
    (root.join("task.json"), root.join("recipes.json"), root)
}

fn execute(task: &str, desk: &mut Fake, mind: &mut Script, task_path: PathBuf, recipes_path: PathBuf) -> Outcome {
    let stop = AtomicBool::new(false);
    Run::new(desk, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path, recipes_path)
        .go(task, "", mind)
}

fn ready_desk() -> Fake {
    Fake {
        scene: screen(
            "Browser",
            vec![control("AXButton", "One", 1.0), control("AXButton", "Two", 2.0), control("AXButton", "Three", 3.0)],
        ),
        ..Default::default()
    }
}

fn record(task: String, kind: &str, start: Instant, out: &Outcome, model_calls: usize) -> Row {
    Row {
        task,
        kind: kind.into(),
        wall_ms: start.elapsed().as_millis(),
        rounds: out.rounds,
        steps: out.steps,
        model_calls,
        success: out.error.is_none(),
    }
}

#[test]
#[ignore]
fn deterministic_glide_bench() {
    let mut rows = Vec::with_capacity(31);
    let instant_tasks = [
        "go back",
        "go forward",
        "refresh",
        "reload",
        "new window",
        "close window",
        "zoom in",
        "zoom out",
        "minimize",
        "find bench result",
    ];
    for (index, task) in instant_tasks.into_iter().enumerate() {
        let (task_path, recipes_path, root) = paths("instant");
        let mut desk = Fake::default();
        let mut mind = Script::default();
        let start = Instant::now();
        let out = execute(task, &mut desk, &mut mind, task_path, recipes_path);
        let row = record(format!("instant-{:02}", index + 1), "instant", start, &out, mind.asked.len());
        assert!(row.success, "{} failed: {:?}", row.task, out.error);
        assert_eq!(row.model_calls, 0);
        rows.push(row);
        std::fs::remove_dir_all(root).unwrap();
    }

    for index in 0..10 {
        let (task_path, recipes_path, root) = paths("recipe");
        let task = format!("review the draft page {index}");
        let mut seed_desk = ready_desk();
        let mut seed_mind = Script { plans: vec!["scroll down\ndone"], ..Default::default() };
        let seeded = execute(&task, &mut seed_desk, &mut seed_mind, task_path.clone(), recipes_path.clone());
        assert!(seeded.error.is_none(), "recipe seed failed: {:?}", seeded.error);
        assert_eq!(super::read_recipes(&recipes_path).len(), 1);

        let mut desk = ready_desk();
        let mut mind = Script::default();
        let start = Instant::now();
        let out = execute(&task, &mut desk, &mut mind, task_path, recipes_path.clone());
        let row = record(format!("recipe-{:02}", index + 1), "recipe replay", start, &out, mind.asked.len());
        assert!(row.success, "{} failed: {:?}", row.task, out.error);
        assert_eq!((row.rounds, row.model_calls, row.steps), (0, 0, 1));
        rows.push(row);
        std::fs::remove_dir_all(root).unwrap();
    }

    for index in 0..10 {
        let (task_path, recipes_path, root) = paths("model");
        let task = format!("inspect the report section {index}");
        let mut desk = Fake {
            scene: ready_desk().scene,
            failures_remaining: if index < 3 { 1 } else { 0 },
            ..Default::default()
        };
        let plans = if index < 3 {
            vec!["scroll down", "scroll down\nsay Finished.\ndone"]
        } else {
            vec!["scroll down\nlook", "say Finished.\ndone"]
        };
        let mut mind = Script { plans, ..Default::default() };
        let start = Instant::now();
        let out = execute(&task, &mut desk, &mut mind, task_path, recipes_path);
        let row = record(format!("model-{:02}", index + 1), "multi-round model", start, &out, mind.asked.len());
        assert!(row.success, "{} failed: {:?}", row.task, out.error);
        assert_eq!(row.rounds, 2);
        assert_eq!(row.model_calls, 2);
        if index < 3 {
            assert_eq!(desk.failures_remaining, 0);
        }
        rows.push(row);
        std::fs::remove_dir_all(root).unwrap();
    }

    let (task_path, recipes_path, root) = paths("long");
    let task = "write a long progress log";
    let plan = Box::leak(format!("{}done", "scroll down\n".repeat(120)).into_boxed_str());
    let mut desk = ready_desk();
    let mut mind = Script {
        plans: vec![plan, "The long task has been recorded."],
        observe_path: Some(task_path.clone()),
        ..Default::default()
    };
    let start = Instant::now();
    let out = execute(task, &mut desk, &mut mind, task_path.clone(), recipes_path.clone());
    let row = record("long-120-step".into(), "long task", start, &out, mind.asked.len());
    assert!(row.success, "{} failed: {:?}", row.task, out.error);
    assert_eq!(row.steps, 120);
    assert_eq!(row.model_calls, 2);
    assert!(mind.systems.iter().any(|system| system == SHORTEN_PROMPT));
    assert!(mind.observed_saved_steps.contains(&120));
    assert!(!task_path.exists());
    rows.push(row);
    std::fs::remove_dir_all(root).unwrap();

    assert_eq!(rows.len(), 31);
    assert!(rows.iter().all(|row| row.success));
    println!("{:<18} {:<20} {:>8} {:>7} {:>7} {:>8} {:>7}", "Task", "Kind", "Wall ms", "Rounds", "Steps", "Calls", "Success");
    for row in &rows {
        println!(
            "{:<18} {:<20} {:>8} {:>7} {:>7} {:>8} {:>7}",
            row.task,
            row.kind,
            row.wall_ms,
            row.rounds,
            row.steps,
            row.model_calls,
            row.success
        );
    }

    let output = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bench-results/glidebench.json");
    std::fs::create_dir_all(output.parent().unwrap()).unwrap();
    std::fs::write(&output, serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
    println!("Wrote {}", output.display());
}
