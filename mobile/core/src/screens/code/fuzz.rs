use std::time::{Duration, Instant};

use super::paint;
use crate::safe::Dice;

#[test]
fn code_colouring_stands_fuzzing() {
    let started = Instant::now();
    let mut d = Dice::new(3);
    let bits = ["\"", "'", "`", "//", "/*", "*/", "#", "--", "fn", " ", "let", "0x", "1.5", "é", "\\", "{", "}", "<", ">", "\t", "r#\"", "\u{202e}"];
    for lang in ["rust", "python", "js", "go", "shell", "html", "css", "json", "sql", "swift", "text", "markdown", ""] {
        for _ in 0..80 {
            let line = d.text(&bits, 40);
            let got = paint::tokens(&line, lang);
            let back: String = got.iter().map(|(_, s)| s.as_str()).collect();
            assert_eq!(back, line, "{lang}");
        }
    }
    let long = "x = \"".to_string() + &"a".repeat(200_000);
    let t = Instant::now();
    let _ = paint::tokens(&long, "python");
    assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}
