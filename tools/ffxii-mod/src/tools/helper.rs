use crate::ops::Ctx;
use serde_json::Value;

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![]
}

pub fn call(_ctx: &mut Ctx, _op: &str, _a: &Value) -> Option<Result<Value, String>> {
    None
}
