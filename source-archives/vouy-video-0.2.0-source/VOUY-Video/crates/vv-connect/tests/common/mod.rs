//! A very small test runner for tests that start their own program again as a child.

use std::panic::catch_unwind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

pub type Test = (&'static str, fn());

/// Runs all tests whose name contains the first argument, a few at a time.
pub fn run(tests: &[Test]) {
    let wanted: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
    let list: Vec<&Test> = tests.iter().filter(|(name, _)| wanted.is_empty() || wanted.iter().any(|w| name.contains(w.as_str()))).collect();
    if std::env::args().any(|a| a == "--list") {
        list.iter().for_each(|(name, _)| println!("{name}: test"));
        return;
    }
    println!("\nrunning {} tests", list.len());
    let (next, failed, started) = (AtomicUsize::new(0), AtomicUsize::new(0), Instant::now());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some((name, test)) = list.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let at = Instant::now();
                    let ok = catch_unwind(test).is_ok();
                    println!("test {name} ... {} ({:.2}s)", if ok { "ok" } else { "FAILED" }, at.elapsed().as_secs_f32());
                    failed.fetch_add(usize::from(!ok), Ordering::SeqCst);
                }
            });
        }
    });
    let failed = failed.into_inner();
    let word = if failed == 0 { "ok" } else { "FAILED" };
    println!("\ntest result: {word}. {} passed; {failed} failed; finished in {:.2}s\n", list.len() - failed, started.elapsed().as_secs_f32());
    if failed > 0 {
        std::process::exit(101);
    }
}
