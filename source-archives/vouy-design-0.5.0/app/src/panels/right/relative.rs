//! `+10`, `*2` and `/2` in a number field: each selected layer changes from its own value.

use super::{Prop, parse};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Typed {
    Is(f32),
    Add(f32),
    Times(f32),
}

impl Typed {
    /// Reads what a field has. Sums that begin with a number, and `-8`, are plain values.
    pub fn read(text: &str, prop: Prop) -> Option<Self> {
        let text = text.trim();
        let rest = || parse(&text[1..]);
        let typed = match text.chars().next()? {
            '+' => Self::Add(rest()?),
            '*' | '×' => Self::Times(parse(text.trim_start_matches(['*', '×']))?),
            '/' => Self::Times(1. / rest().filter(|v| *v != 0.)?),
            _ => Self::Is(parse(text)?),
        };
        let never_none = matches!(prop, Prop::W | Prop::H | Prop::FontSize);
        (!never_none || typed != Self::Times(0.)).then_some(typed)
    }

    pub fn of(self, old: Option<f32>) -> f32 {
        match (self, old) {
            (Self::Is(v), _) => v,
            (Self::Add(v), old) => old.unwrap_or(0.) + v,
            (Self::Times(v), old) => old.unwrap_or(0.) * v,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_start_with_a_sign() {
        let read = |text| Typed::read(text, Prop::W).map(|t| t.of(Some(100.)));
        assert_eq!(read("+10"), Some(110.));
        assert_eq!(read("+-10"), Some(90.));
        assert_eq!(read(" *1.5"), Some(150.));
        assert_eq!(read("×2"), Some(200.));
        assert_eq!(read("/4"), Some(25.));
        assert_eq!(read("-8"), Some(-8.));
        assert_eq!(read("20*4"), Some(80.));
        assert_eq!(read("+10*2"), Some(120.));
        for bad in ["+", "*", "/0", "*0", "", "/", "*x"] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}
