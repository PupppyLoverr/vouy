use serde_json::Value;

use super::{Answer, Live, unknown};

pub async fn live(_at: &Live, _verb: &str, _ask: &Value) -> Answer {
    Err(unknown())
}
