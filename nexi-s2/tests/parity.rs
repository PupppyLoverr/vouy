//! Parity test: Rust inference must match the PyTorch reference outputs
//! within float tolerance on fixed fixtures exported by parity_check.py.

use nexi_s2::{Model, hash_tok};
use std::path::Path;

fn parse_fixture_array(json: &str, key: &str) -> Vec<f32> {
    let pat = format!("\"{}\": [", key);
    let mut out = Vec::new();
    let mut rest = json;
    while let Some(p) = rest.find(&pat) {
        let after = &rest[p + pat.len()..];
        let end = after.find(']').unwrap();
        for tok in after[..end].split(',') {
            let t = tok.trim();
            if !t.is_empty() {
                out.push(t.parse().unwrap());
            }
        }
        rest = &after[end..];
    }
    out
}

fn split_cases(json: &str) -> Vec<String> {
    // fixtures are pretty-printed with indent=1: cases split on '\n  },\n  {' boundaries is fragile.
    // simpler: split on '"goal":' and reattach
    let mut cases = Vec::new();
    let parts: Vec<&str> = json.split("\"goal\":").collect();
    for part in parts.iter().skip(1) {
        cases.push(format!("\"goal\":{}", part));
    }
    cases
}

fn json_string_field(case: &str, key: &str) -> String {
    let pat = format!("\"{}\": \"", key);
    let p = case.find(&pat).unwrap();
    let rest = &case[p + pat.len()..];
    let end = rest.find('"').unwrap();
    rest[..end].to_string()
}

fn parse_candidates(case: &str) -> Vec<(String, String)> {
    // candidate objects contain "action": and "label":
    let mut out = Vec::new();
    let mut rest = case;
    loop {
        let ap = match rest.find("\"action\":") {
            Some(p) => p,
            None => break,
        };
        let after = &rest[ap..];
        let lp = match after.find("\"label\":") {
            Some(p) => p,
            None => break,
        };
        let act = json_string_field(after, "action");
        let lab = json_string_field(after, "label");
        out.push((act, lab));
        rest = &after[lp + 10..];
    }
    // dedupe guard: only first N candidates before "probs" section
    out
}

#[test]
fn rust_matches_python() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let model = Model::load_file(&dir.join("tests/test-model.bin")).expect("load model");
    let fixtures = std::fs::read_to_string(dir.join("tests/parity_fixtures.json")).unwrap();
    for case in split_cases(&fixtures) {
        let goal = json_string_field(&case, "goal");
        // truncate case at "probs" so candidate parsing doesn't hit answer fields
        let cand_section = case.split("\"probs\":").next().unwrap();
        let cands = parse_candidates(cand_section);
        assert!(!cands.is_empty(), "no candidates parsed for goal {}", goal);
        let pairs: Vec<(&str, &str)> = cands.iter().map(|(a, l)| (a.as_str(), l.as_str())).collect();
        let d = model.decide(&goal, &pairs).expect("decide");
        // expected probs: the FIRST array in the case labeled "probs"
        let exp_probs = parse_fixture_array(&case, "probs");
        assert_eq!(exp_probs.len(), cands.len(), "probs len mismatch for {}", goal);
        for (i, (got, want)) in d.probs.iter().zip(exp_probs.iter()).enumerate() {
            assert!(
                (got - want).abs() < 0.02,
                "goal '{}' cand {} prob mismatch: rust {:.4} vs python {:.4}",
                goal, i, got, want
            );
        }
        let abpat = "\"abstain_prob\": ";
        let abp = case.find(abpat).expect("abstain_prob field");
        let abrest = &case[abp + abpat.len()..];
        let abend = abrest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(abrest.len());
        let exp_ab: f32 = abrest[..abend].trim().parse().expect("abstain float");
        assert!(
            (d.abstain_prob - exp_ab).abs() < 0.02,
            "goal '{}' abstain mismatch: rust {:.4} vs python {:.4}",
            goal, d.abstain_prob, exp_ab
        );
    }
}

#[test]
fn fnv_hash_is_stable() {
    // regression anchor: exact values for fixed words (python-computed)
    assert_eq!(hash_tok("click"), vec![1551804527usize % 4096]);
    assert_eq!(hash_tok("Save"), hash_tok("save"));
    assert_eq!(hash_tok("log in").len(), 2);
}

#[test]
fn malformed_checkpoints_are_rejected() {
    let bytes = include_bytes!("test-model.bin");
    assert!(nexi_s2::Model::load(&bytes[..3]).is_err());
    assert!(nexi_s2::Model::load(&bytes[..bytes.len()-4]).is_err());
    let mut broken = bytes.to_vec();
    let end = broken.len();
    broken[end-4..].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(nexi_s2::Model::load(&broken).is_err());
}
