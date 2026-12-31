use serde_json::Value;

use super::{Answer, Place, unknown};

pub fn answer(_at: &Place, _verb: &str, _ask: &Value) -> Answer {
    Err(unknown())
}
