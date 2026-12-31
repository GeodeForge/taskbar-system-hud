//! On Linux, the few calls of Windows' JSON reader that the connector and other.rs make, answered by serde_json, so that
//! both are the same code on both systems.

use serde_json::{Map, Value};

pub type Result<T> = std::result::Result<T, ()>;

/// Stands in for Windows' string type, which the connector builds its names and texts from.
pub struct HSTRING(String);

impl From<&str> for HSTRING {
    fn from(text: &str) -> HSTRING {
        HSTRING(text.into())
    }
}

impl From<String> for HSTRING {
    fn from(text: String) -> HSTRING {
        HSTRING(text)
    }
}

impl From<&String> for HSTRING {
    fn from(text: &String) -> HSTRING {
        HSTRING(text.clone())
    }
}

impl std::fmt::Display for HSTRING {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum JsonValueType {
    Null,
    Boolean,
    Number,
    String,
    Array,
    Object,
}

#[derive(Clone, Debug)]
pub struct JsonValue(Value);

#[derive(Clone, Debug)]
pub struct JsonObject(Map<String, Value>);

#[derive(Clone, Debug)]
pub struct JsonArray(Vec<Value>);

impl JsonValue {
    #[allow(non_snake_case)]
    pub fn CreateStringValue(text: &HSTRING) -> Result<JsonValue> {
        Ok(JsonValue(Value::String(text.0.clone())))
    }

    #[allow(non_snake_case)]
    pub fn ValueType(&self) -> Result<JsonValueType> {
        Ok(match self.0 {
            Value::Null => JsonValueType::Null,
            Value::Bool(_) => JsonValueType::Boolean,
            Value::Number(_) => JsonValueType::Number,
            Value::String(_) => JsonValueType::String,
            Value::Array(_) => JsonValueType::Array,
            Value::Object(_) => JsonValueType::Object,
        })
    }

    #[allow(non_snake_case)]
    pub fn Stringify(&self) -> Result<HSTRING> {
        serde_json::to_string(&self.0).map(HSTRING).map_err(|_| ())
    }

    #[allow(non_snake_case)]
    pub fn GetObject(&self) -> Result<JsonObject> {
        self.0.as_object().cloned().map(JsonObject).ok_or(())
    }

    #[allow(non_snake_case)]
    pub fn GetString(&self) -> Result<HSTRING> {
        self.0.as_str().map(HSTRING::from).ok_or(())
    }

    #[allow(non_snake_case)]
    pub fn GetNumber(&self) -> Result<f64> {
        self.0.as_f64().ok_or(())
    }

    #[allow(non_snake_case, dead_code)]
    pub fn GetBoolean(&self) -> Result<bool> {
        self.0.as_bool().ok_or(())
    }

    #[allow(non_snake_case, dead_code)]
    pub fn GetArray(&self) -> Result<JsonArray> {
        self.0.as_array().cloned().map(JsonArray).ok_or(())
    }
}

impl JsonObject {
    /// Only an object is taken, as Windows' reader takes it.
    #[allow(non_snake_case)]
    pub fn Parse(text: &HSTRING) -> Result<JsonObject> {
        match serde_json::from_str::<Value>(&text.0) {
            Ok(Value::Object(map)) => Ok(JsonObject(map)),
            _ => Err(()),
        }
    }

    #[allow(non_snake_case)]
    pub fn HasKey(&self, name: &HSTRING) -> Result<bool> {
        Ok(self.0.contains_key(&name.0))
    }

    #[allow(non_snake_case)]
    pub fn GetNamedValue(&self, name: &HSTRING) -> Result<JsonValue> {
        self.0.get(&name.0).cloned().map(JsonValue).ok_or(())
    }

    #[allow(non_snake_case)]
    pub fn Size(&self) -> Result<u32> {
        Ok(self.0.len() as u32)
    }

    #[allow(non_snake_case)]
    pub fn GetNamedNumber(&self, name: &HSTRING) -> Result<f64> {
        self.0.get(&name.0).and_then(Value::as_f64).ok_or(())
    }

    #[allow(non_snake_case)]
    pub fn GetNamedString(&self, name: &HSTRING) -> Result<HSTRING> {
        self.0.get(&name.0).and_then(Value::as_str).map(HSTRING::from).ok_or(())
    }

    #[allow(non_snake_case)]
    pub fn GetNamedBoolean(&self, name: &HSTRING) -> Result<bool> {
        self.0.get(&name.0).and_then(Value::as_bool).ok_or(())
    }

    #[allow(non_snake_case)]
    pub fn GetNamedArray(&self, name: &HSTRING) -> Result<JsonArray> {
        self.0.get(&name.0).and_then(Value::as_array).cloned().map(JsonArray).ok_or(())
    }

    #[allow(non_snake_case)]
    pub fn GetNamedObject(&self, name: &HSTRING) -> Result<JsonObject> {
        self.0.get(&name.0).and_then(Value::as_object).cloned().map(JsonObject).ok_or(())
    }
}

#[allow(dead_code)]
impl JsonArray {
    #[allow(non_snake_case)]
    pub fn Size(&self) -> Result<u32> {
        Ok(self.0.len() as u32)
    }

    #[allow(non_snake_case)]
    pub fn GetObjectAt(&self, at: u32) -> Result<JsonObject> {
        self.0.get(at as usize).and_then(Value::as_object).cloned().map(JsonObject).ok_or(())
    }

    #[allow(non_snake_case)]
    pub fn GetStringAt(&self, at: u32) -> Result<HSTRING> {
        self.0.get(at as usize).and_then(Value::as_str).map(HSTRING::from).ok_or(())
    }
}
