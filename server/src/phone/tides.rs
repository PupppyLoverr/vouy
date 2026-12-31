use serde_json::Value;

use super::{Answer, Live, Place, unknown};

pub const LIVE: &[&str] = &[];

pub fn answer(_at: &Place, _verb: &str, _ask: &Value) -> Answer {
    Err(unknown())
}

pub async fn live(_at: &Live, _verb: &str, _ask: &Value) -> Answer {
    Err(unknown())
}
