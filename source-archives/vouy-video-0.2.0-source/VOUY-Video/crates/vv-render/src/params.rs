use vv_core::registry::Def;
use vv_core::{ParamMap, Value};

/// Settings of one effect, generator or transition at one moment.
#[derive(Clone, Copy)]
pub struct Params<'a> {
    pub def: &'static Def,
    pub map: &'a ParamMap,
    pub frame: f64,
    pub fps: f64,
}

impl<'a> Params<'a> {
    pub fn new(def: &'static Def, map: &'a ParamMap, frame: f64, fps: f64) -> Self {
        Params { def, map, frame, fps }
    }

    pub fn get(&self, key: &str) -> Value {
        self.def.value(self.map, key, self.frame, self.fps)
    }

    /// The value at another frame, for motion blur and trails.
    pub fn at(&self, key: &str, frame: f64) -> Value {
        self.def.value(self.map, key, frame, self.fps)
    }

    pub fn num(&self, key: &str) -> f32 {
        self.get(key).num() as f32
    }

    pub fn bool(&self, key: &str) -> bool {
        self.get(key).bool()
    }

    pub fn point(&self, key: &str) -> [f32; 2] {
        self.get(key).point().map(|v| v as f32)
    }

    /// Straight RGBA, 0 to 1, in working values.
    pub fn color(&self, key: &str) -> [f32; 4] {
        self.get(key).color()
    }

    pub fn text(&self, key: &str) -> String {
        self.get(key).text()
    }

    /// x, y pairs sorted by x.
    pub fn curve(&self, key: &str) -> Vec<[f32; 2]> {
        let mut p: Vec<[f32; 2]> = self.get(key).list().chunks_exact(2).map(|c| [c[0] as f32, c[1] as f32]).collect();
        p.sort_by(|a, b| a[0].total_cmp(&b[0]));
        p
    }
}
