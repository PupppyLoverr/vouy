fn list(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(str::to_string).collect()
}

fn same(heard: &[String], said: &[String]) -> Vec<bool> {
    let (n, m) = (heard.len(), said.len());
    let mut best = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            best[i][j] = if heard[i] == said[j] { best[i + 1][j + 1] + 1 } else { best[i + 1][j].max(best[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![false; n]);
    while i < n && j < m {
        if heard[i] == said[j] {
            out[i] = true;
            i += 1;
            j += 1;
        } else if best[i + 1][j] >= best[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

const SHORT: [&str; 7] = ["stop", "wait", "no", "yes", "ok", "okay", "cancel"];

pub fn own(heard: &str, said: &str) -> String {
    let said = list(said);
    let whole: Vec<&str> = heard.split_whitespace().collect();
    if said.is_empty() || whole.is_empty() {
        return heard.trim().to_string();
    }
    let bare: Vec<String> = whole.iter().map(|w| list(w).join("")).collect();
    let said: Vec<String> = said[said.len().saturating_sub(400)..].to_vec();
    let from = bare.len().saturating_sub(400);
    let hits = same(&bare[from..], &said);
    let (mut count, mut cut, mut near, mut far) = (0usize, 0, 0usize, 0usize);
    for (i, hit) in hits.iter().enumerate() {
        if !*hit {
            far += 1;
            continue;
        }
        count += 1;
        near += 1;
        if count * 4 >= (i + 1) * 3 && near >= far {
            (cut, near, far) = (i + 1, 0, 0);
        }
    }
    if cut == 0 && from == 0 {
        return whole.join(" ");
    }
    let rest = &whole[from + cut..];
    let clear = rest.len() > 1 || bare.last().is_some_and(|w| !rest.is_empty() && SHORT.contains(&w.as_str()) && !said.contains(w));
    if clear { rest.join(" ") } else { String::new() }
}

#[cfg(test)]
mod tests {
    use super::own;

    #[test]
    fn its_own_voice_is_not_the_person() {
        let said = "The third card is shorter. Want me to fix it?";
        for heard in ["the", "the third", "the third card is", "the third card is shorter want me to fix it", "the third cod is shorter", "the third cod", "the third cod is", "The third card is shorter once me to fix it"] {
            assert_eq!(own(heard, said), "", "{heard:?}");
        }
    }

    #[test]
    fn the_person_is_heard_over_it() {
        let said = "The third card is shorter. Want me to fix it?";
        assert_eq!(own("the third card is stop", said), "stop");
        assert_eq!(own("the third card is shorter no leave it", said), "no leave it");
        assert_eq!(own("open the settings page instead", said), "open the settings page instead");
        assert_eq!(own("hold on a second", said), "hold on a second");
        assert_eq!(own("yes fix it", said), "yes fix it");
        assert_eq!(own("anything", ""), "anything");
    }

    #[test]
    fn long_answers_stay_quick() {
        let said = "one two three four five six seven eight nine ten ".repeat(400);
        let at = std::time::Instant::now();
        assert_eq!(own(&said, &said), "");
        assert!(at.elapsed().as_millis() < 400, "{:?}", at.elapsed());
    }
}
