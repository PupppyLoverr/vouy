//! Short ways to write parameters, keyframes and layers.

use vv_core::{Ease, Key, Param, ParamMap, Value};

/// `map! { size: 40.0, color: "#fff" }`
macro_rules! map {
    ($($k:ident : $v:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut m = vv_core::ParamMap::new();
        $(m.insert(stringify!($k).to_string(), vv_core::Param::from($v));)*
        m
    }};
}

/// `stack![color { contrast: 10.0 }, vignette { amount: 30.0 }]`
macro_rules! stack {
    ($($kind:ident { $($k:ident : $v:expr),* $(,)? }),* $(,)?) => {
        vec![$((stringify!($kind).to_string(), crate::kit::map! { $($k: $v),* })),*]
    };
}

pub(crate) use {map, stack};

pub type Stack = Vec<(String, ParamMap)>;

/// Keyframes from times in frames.
pub fn keys<V: Into<Value> + Clone>(list: &[(i64, V, Ease)]) -> Param {
    let keys: Vec<Key> = list.iter().map(|(t, v, e)| Key { t: *t, v: v.clone().into(), ease: *e }).collect();
    let first: Value = list[0].1.clone().into();
    Param { keys, ..first.into() }
}

pub fn expr(value: impl Into<Value>, text: impl Into<String>) -> Param {
    let value: Value = value.into();
    Param { expr: Some(text.into()), ..value.into() }
}

pub fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}
