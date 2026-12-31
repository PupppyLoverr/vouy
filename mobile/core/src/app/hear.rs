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

impl Hearing {
    pub fn take(&mut self, text: &str) -> String {
        let text = text.trim();
        if !text.is_empty() {
            let (was, now) = (self.last.split_whitespace().count(), text.split_whitespace().count());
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
    fn a_corrected_word_is_not_kept_twice() {
        let mut h = Hearing::default();
        h.take("wreck a nice beach");
        assert_eq!(h.take("recognise speech"), "recognise speech");
        assert_eq!(h.take("recognise speech well"), "recognise speech well");
    }
}
