#[derive(Default)]
pub struct Hearing {
    base: String,
    last: String,
}

fn join(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ => format!("{a} {b}"),
    }
}

fn length(s: &str) -> usize {
    if s.contains(char::is_whitespace) || !s.chars().any(wide) { s.split_whitespace().count() } else { s.chars().count() }
}

pub fn wide(c: char) -> bool {
    matches!(c as u32, 0x0e00..=0x0eff | 0x1000..=0x109f | 0x1780..=0x17ff | 0x2e80..=0xa4cf | 0xf900..=0xfaff | 0x20000..=0x3ffff)
}

impl Hearing {
    pub fn take(&mut self, text: &str) -> String {
        let text = text.trim();
        if !text.is_empty() {
            let (was, now) = (length(&self.last), length(text));
            if was >= now + 3 && now * 2 <= was {
                self.base = join(&self.base, &self.last);
            }
            self.last = text.to_string();
        }
        join(&self.base, &self.last)
    }
}

#[cfg(test)]
mod tests {
    use super::Hearing;

    #[test]
    fn a_pause_never_drops_the_words_before_it() {
        let mut h = Hearing::default();
        assert_eq!(h.take("make the"), "make the");
        assert_eq!(h.take("make the button blue"), "make the button blue");
        assert_eq!(h.take("then"), "make the button blue then");
        assert_eq!(h.take("then run the tests"), "make the button blue then run the tests");
        assert_eq!(h.take(""), "make the button blue then run the tests");
    }

    #[test]
    fn a_pause_keeps_the_words_of_languages_written_without_spaces() {
        for (first, start, whole) in [("把登录按钮改成蓝色", "然后", "然后运行测试"), ("ログインボタンを青くして", "それ", "それからテストして"), ("เปลี่ยนปุ่มเป็นสีฟ้า", "แล้ว", "แล้วรันเทสต์")] {
            let mut h = Hearing::default();
            assert_eq!(h.take(first), first);
            assert_eq!(h.take(start), format!("{first} {start}"));
            assert_eq!(h.take(whole), format!("{first} {whole}"));
        }
        let mut h = Hearing::default();
        h.take("把登陆按钮改成蓝色");
        assert_eq!(h.take("把登录按钮改成蓝色的"), "把登录按钮改成蓝色的");
    }

    #[test]
    fn a_corrected_word_is_not_kept_twice() {
        let mut h = Hearing::default();
        h.take("wreck a nice beach");
        assert_eq!(h.take("recognise speech"), "recognise speech");
        assert_eq!(h.take("recognise speech well"), "recognise speech well");
    }
}
