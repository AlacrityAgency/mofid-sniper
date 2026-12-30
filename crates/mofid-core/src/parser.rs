use crate::models::MofidPanel;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBrokerResponse {
    pub success: bool,
    pub broker_order_id: Option<String>,
    pub message: String,
}

/// Strictly validates Mofid Orbis & ApiGateway JSON envelopes.
/// Fixes legacy Bug #2: HTTP 200 NEVER counts as success unless the JSON payload explicitly confirms acceptance
/// and contains no error/rejection flags.
pub fn parse_broker_order_response(
    panel: MofidPanel,
    http_status: u16,
    body_text: &str,
) -> ParsedBrokerResponse {
    let trimmed = body_text.trim();
    if !(200..300).contains(&http_status) {
        let detail = extract_error_message_from_str(trimmed)
            .unwrap_or_else(|| format!("خطای سرور کارگزاری (HTTP {http_status})"));
        return ParsedBrokerResponse {
            success: false,
            broker_order_id: None,
            message: detail,
        };
    }

    let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
        return ParsedBrokerResponse {
            success: false,
            broker_order_id: None,
            message: format!(
                "پاسخ نامعتبر از سرور {} (JSON نبود؛ HTTP {http_status})",
                panel.label_fa()
            ),
        };
    };

    let explicit_flag = val
        .get("isSuccessful")
        .or_else(|| val.get("isSuccessfull"))
        .or_else(|| val.get("isSuccess"))
        .or_else(|| val.get("success"))
        .and_then(Value::as_bool);

    let has_errors_array = val
        .get("errors")
        .or_else(|| val.get("errorMessages"))
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());

    let error_code_nonzero = val
        .get("errorCode")
        .or_else(|| val.get("code"))
        .and_then(Value::as_i64)
        .is_some_and(|c| c != 0);

    let order_id = extract_order_id(&val);
    let err_msg = extract_error_message(&val);

    if explicit_flag == Some(false) || has_errors_array || error_code_nonzero {
        return ParsedBrokerResponse {
            success: false,
            broker_order_id: None,
            message: err_msg.unwrap_or_else(|| "سفارش توسط کارگزاری رد شد".into()),
        };
    }

    if explicit_flag == Some(true) || order_id.is_some() {
        let msg = err_msg.unwrap_or_else(|| match &order_id {
            Some(oid) => format!("سفارش با موفقیت ثبت شد (شناسه: {oid})"),
            None => "سفارش با موفقیت توسط هسته کارگزاری پذیرفته شد".into(),
        });
        return ParsedBrokerResponse {
            success: true,
            broker_order_id: order_id,
            message: msg,
        };
    }

    ParsedBrokerResponse {
        success: false,
        broker_order_id: None,
        message: err_msg.unwrap_or_else(|| {
            "پاسخ سرور فاقد تاییدیه صریح ثبت سفارش بود (رد خودکار برای جلوگیری از موفقیت کاذب)"
                .into()
        }),
    }
}

fn extract_order_id(val: &Value) -> Option<String> {
    let candidates = [
        val.get("orderId"),
        val.get("id"),
        val.get("data").and_then(|d| d.get("orderId")),
        val.get("data").and_then(|d| d.get("id")),
        val.get("order").and_then(|d| d.get("id")),
        val.get("order").and_then(|d| d.get("orderId")),
        val.get("result").and_then(|d| d.get("orderId")),
    ];
    for cand in candidates.into_iter().flatten() {
        if let Some(s) = cand.as_str() {
            let clean = s.trim();
            if !clean.is_empty() && clean != "0" {
                return Some(clean.to_string());
            }
        } else if let Some(n) = cand.as_i64() {
            if n > 0 {
                return Some(n.to_string());
            }
        }
    }
    None
}

fn extract_error_message_from_str(raw: &str) -> Option<String> {
    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        if let Some(msg) = extract_error_message(&v) {
            return Some(msg);
        }
    }
    let clean = raw.trim();
    if clean.is_empty() {
        None
    } else {
        Some(clean.chars().take(180).collect())
    }
}

fn extract_error_message(val: &Value) -> Option<String> {
    if let Some(arr) = val
        .get("errors")
        .or_else(|| val.get("errorMessages"))
        .and_then(Value::as_array)
    {
        let msgs: Vec<String> = arr
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .map(|s| s.trim().to_string())
                    .or_else(|| {
                        item.get("message")
                            .or_else(|| item.get("description"))
                            .and_then(Value::as_str)
                            .map(|s| s.trim().to_string())
                    })
            })
            .filter(|s| !s.is_empty())
            .collect();
        if !msgs.is_empty() {
            return Some(msgs.join(" | "));
        }
    }

    for key in [
        "message",
        "messageDesc",
        "MessageDesc",
        "errorMessage",
        "error",
        "detail",
        "title",
    ] {
        if let Some(s) = val.get(key).and_then(Value::as_str) {
            let clean = s.trim();
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
        }
        if let Some(s) = val
            .get("data")
            .and_then(|d| d.get(key))
            .and_then(Value::as_str)
        {
            let clean = s.trim();
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rejects_http_200_false_success() {
        let body = r#"{"isSuccessful": false, "message": "قدرت خرید کافی نیست"}"#;
        let parsed = parse_broker_order_response(MofidPanel::MofidOnline, 200, body);
        assert!(!parsed.success);
        assert!(parsed.message.contains("قدرت خرید"));
    }

    #[test]
    fn test_rejects_empty_http_200_object() {
        let parsed = parse_broker_order_response(MofidPanel::EasyTrader, 200, "{}");
        assert!(!parsed.success);
    }

    #[test]
    fn test_accepts_valid_orbis_order_id() {
        let body = r#"{"isSuccessful": true, "data": {"orderId": "98421033"}}"#;
        let parsed = parse_broker_order_response(MofidPanel::EasyTrader, 200, body);
        assert!(parsed.success);
        assert_eq!(parsed.broker_order_id.as_deref(), Some("98421033"));
    }
}
