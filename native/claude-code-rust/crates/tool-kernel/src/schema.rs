use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolInputValidationError {
    pub code: String,
    pub message: String,
    pub path: String,
}

impl ToolInputValidationError {
    fn new(code: &str, message: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            path: path.into(),
        }
    }
}

pub fn validate_json_input(schema: &Value, input: &Value) -> Result<(), ToolInputValidationError> {
    validate_value(schema, input, "$")
}

fn validate_value(
    schema: &Value,
    value: &Value,
    path: &str,
) -> Result<(), ToolInputValidationError> {
    if let Some(expected) = schema.get("type").and_then(Value::as_str) {
        let valid = match expected {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => true,
        };
        if !valid {
            return Err(ToolInputValidationError::new(
                "invalid_type",
                format!("{path} must be {expected}"),
                path,
            ));
        }
    }
    if let (Some(required), Some(object)) = (
        schema.get("required").and_then(Value::as_array),
        value.as_object(),
    ) {
        for name in required.iter().filter_map(Value::as_str) {
            if !object.contains_key(name) {
                return Err(ToolInputValidationError::new(
                    "missing_required_property",
                    format!("missing required property: {name}"),
                    format!("{path}.{name}"),
                ));
            }
        }
    }
    if let (Some(properties), Some(object)) = (
        schema.get("properties").and_then(Value::as_object),
        value.as_object(),
    ) {
        for (name, child_schema) in properties {
            if let Some(child) = object.get(name) {
                validate_value(child_schema, child, &format!("{path}.{name}"))?;
            }
        }
    }
    if let (Some(item_schema), Some(items)) = (schema.get("items"), value.as_array()) {
        for (index, item) in items.iter().enumerate() {
            validate_value(item_schema, item, &format!("{path}[{index}]"))?;
        }
    }
    Ok(())
}
