//! The marks that language models put into their answers.

use std::ops::Range;

/// How a piece of an answer is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Strong,
    Code,
}

/// Reads the marks that language models put into their answers: bold, code, headings and lists. Gives the text without them.
pub fn marked(text: &str) -> (String, Vec<(Range<usize>, Mark)>) {
    let (mut out, mut marks) = (String::with_capacity(text.len()), vec![]);
    let mut fence = false;
    for (n, line) in text.trim().lines().enumerate() {
        if n > 0 {
            out.push('\n');
        }
        if line.trim_start().starts_with("```") {
            fence = !fence;
            out.pop();
            continue;
        }
        let start = out.len();
        if fence {
            out.push_str(line);
            marks.push((start..out.len(), Mark::Code));
            continue;
        }
        let body = line.trim_start();
        let depth = line.len() - body.len();
        let title = body.trim_start_matches('#');
        if title.len() < body.len() && title.starts_with(' ') {
            out.push_str(&title.trim().replace("**", ""));
            marks.push((start..out.len(), Mark::Strong));
            continue;
        }
        out.push_str(&line[..depth]);
        let mut rest = body;
        if let Some(r) = body.strip_prefix("- ").or_else(|| body.strip_prefix("* ")) {
            out.push_str("\u{2022} ");
            rest = r;
        }
        while let Some(at) = rest.find(['*', '`']) {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let (sign, mark) = if rest.starts_with("**") {
                ("**", Mark::Strong)
            } else if rest.starts_with('`') {
                ("`", Mark::Code)
            } else {
                ("", Mark::Strong)
            };
            let end = if sign.is_empty() { None } else { rest[sign.len()..].find(sign).filter(|e| *e > 0) };
            if let Some(end) = end {
                let from = out.len();
                out.push_str(&rest[sign.len()..sign.len() + end]);
                marks.push((from..out.len(), mark));
                rest = &rest[end + 2 * sign.len()..];
            } else {
                let step = sign.len().max(1);
                out.push_str(&rest[..step]);
                rest = &rest[step..];
            }
        }
        out.push_str(rest);
    }
    (out, marks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_of_an_answer_become_styles() {
        let (text, marks) = marked("# Done\n- The film has **35 s**\n- Use `clip_split`, 2 * 3");
        assert_eq!(text, "Done\n\u{2022} The film has 35 s\n\u{2022} Use clip_split, 2 * 3");
        let named: Vec<_> = marks.iter().map(|(r, m)| (&text[r.clone()], *m)).collect();
        assert_eq!(named, [("Done", Mark::Strong), ("35 s", Mark::Strong), ("clip_split", Mark::Code)]);
        // While an answer still arrives, a mark can be open.
        assert_eq!(marked("It has **35").0, "It has **35");
        assert_eq!(marked("****").0, "****");
        assert_eq!(marked("a\n```json\n{\"a\": 1}\n```\nb").0, "a\n{\"a\": 1}\nb");
    }
}
