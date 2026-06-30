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
            code: code.to_string(),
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
    if let Some(expected_type) = schema.get("type").and_then(Value::as_str) {
        let valid = match expected_type {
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
                format!("{} must be of type {}", path, expected_type),
                path,
            ));
        }
    }

    if let Some(allowed) = schema.get("enum").and_then(Value::as_array) {
        if !allowed.contains(value) {
            return Err(ToolInputValidationError::new(
                "invalid_enum_value",
                format!("{} is not one of the allowed values", path),
                path,
            ));
        }
    }

    if let Some(object) = value.as_object() {
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for property in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(property) {
                    return Err(ToolInputValidationError::new(
                        "missing_required_property",
                        format!("Missing required property: {}", property),
                        format!("{}.{}", path, property),
                    ));
                }
            }
        }

        if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
            for (name, property_schema) in properties {
                if let Some(property_value) = object.get(name) {
                    validate_value(
                        property_schema,
                        property_value,
                        &format!("{}.{}", path, name),
                    )?;
                }
            }
        }
    }

    if let (Some(items), Some(values)) = (schema.get("items"), value.as_array()) {
        for (index, item) in values.iter().enumerate() {
            validate_value(items, item, &format!("{}[{}]", path, index))?;
        }
    }

    Ok(())
}
