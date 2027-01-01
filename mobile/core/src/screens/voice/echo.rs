use crate::app::hear::wide;

struct Piece {
    at: usize,
    said: String,
    wide: bool,
}

fn bare(word: &str) -> String {
    word.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '\'').collect()
}

fn pieces(text: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut open: Option<usize> = None;
    let close = |out: &mut Vec<Piece>, open: &mut Option<usize>, to: usize| {
        if let Some(at) = open.take() {
            out.push(Piece { at, said: bare(&text[at..to]), wide: false });
        }
    };
    for (i, c) in text.char_indices() {
        if c.is_whitespace() || wide(c) {
            close(&mut out, &mut open, i);
            if c.is_alphanumeric() {
                out.push(Piece { at: i, said: c.to_lowercase().collect(), wide: true });
            }
        } else {
            open.get_or_insert(i);
        }
    }
    close(&mut out, &mut open, text.len());
    out
}

fn list(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !wide(c) && !c.is_alphanumeric() && c != '\'');
    words.flat_map(pieces).map(|p| p.said).filter(|w| !w.is_empty()).collect()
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

const SHORT: [&str; 23] = [
    "stop", "wait", "no", "yes", "ok", "okay", "cancel", "停", "停下", "停止", "等等", "不", "不要", "不用", "是", "是的", "好", "好的", "可以", "取消", "はい", "ไม่", "ใช่",
];

pub fn own(heard: &str, said: &str) -> String {
    let said = list(said);
    let heard = heard.split_whitespace().collect::<Vec<_>>().join(" ");
    let whole = pieces(&heard);
    if said.is_empty() || whole.is_empty() {
        return heard;
    }
    let bare: Vec<String> = whole.iter().map(|p| p.said.clone()).collect();
    let said = &said[said.len().saturating_sub(400)..];
    let from = bare.len().saturating_sub(400);
    let hits = same(&bare[from..], said);
    let (mut count, mut cut, mut near, mut far) = (0usize, 0, 0usize, 0usize);
    for (i, hit) in hits.iter().enumerate() {
        if !*hit {
            far += 1;
            continue;
        }
        count += 1;
        near += 1;
        let wide = whole[from + i].wide;
        if count * 4 >= (i + 1) * 3 && (near > far || (near == far && !wide)) {
            (cut, near, far) = (i + 1, 0, 0);
        }
    }
    if cut == 0 && from == 0 {
        return heard;
    }
    let Some(first) = whole.get(from + cut) else { return String::new() };
    let rest = &bare[from + cut..];
    let size: usize = whole[from + cut..].iter().map(|p| if p.wide { 1 } else { 2 }).sum();
    let short = || SHORT.iter().any(|s| list(s) == rest) && !said.windows(rest.len()).any(|w| w == rest);
    if size > 2 || short() { heard[first.at..].to_string() } else { String::new() }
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
    fn it_knows_its_voice_in_languages_without_spaces() {
        let said = "第三张卡片比较短。要我修好它吗？";
        for heard in ["第三", "第三张卡片", "第三张卡片比较短要我修好它吗", "第三章卡片比较短"] {
            assert_eq!(own(heard, said), "", "{heard:?}");
        }
        assert_eq!(own("第三张卡片停", said), "停");
        assert_eq!(own("第三张卡片比较短不要", said), "不要");
        assert_eq!(own("第三张卡片比较短请先打开设置页面", said), "请先打开设置页面");
        assert_eq!(own("请打开设置页面", said), "请打开设置页面");
        let said = "3枚目のカードは短いです。直しましょうか？";
        assert_eq!(own("3枚目のカードは短い", said), "");
        assert_eq!(own("3枚目のカードは短いですはい", said), "はい");
        assert_eq!(own("การ์ดใบที่สาม", "การ์ดใบที่สามสั้นกว่า"), "");
    }

    #[test]
    fn long_answers_stay_quick() {
        let said = "one two three four five six seven eight nine ten ".repeat(400);
        let at = std::time::Instant::now();
        assert_eq!(own(&said, &said), "");
        assert!(at.elapsed().as_millis() < 400, "{:?}", at.elapsed());
    }
}
