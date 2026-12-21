//! AI 模型列表（1.3.12，AI 工作台）：拉取 OpenAI 兼容 `GET {base_url}/models`。
//!
//! 解析为纯函数（可单测）：
//! - 标准形态 `{ "data": [ { "id": "model-a" }, ... ] }`；
//! - 兼容形态 `{ "models": [ { "id": "..." } / { "name": "..." } ] }`；
//! - 数组裸形态 `[ { "id": "..." } ]`。
//!
//! 去重、排序；空列表与非法结构报明确中文错误；错误不携带 Key。

/// 从 `/models` 响应文本解析模型 id 列表（去重 + 排序）。
pub fn parse_models_list(text: &str) -> Result<Vec<String>, String> {
    let v: serde_json::Value =
        serde_json::from_str(text.trim()).map_err(|e| format!("模型列表不是有效 JSON：{e}"))?;

    let arr = if let Some(data) = v.get("data").and_then(|x| x.as_array()) {
        data.as_slice()
    } else if let Some(models) = v.get("models").and_then(|x| x.as_array()) {
        models.as_slice()
    } else if let Some(arr) = v.as_array() {
        arr
    } else {
        return Err("模型列表结构无法识别（应为 {data:[{id}]} 或 {models:[{id|name}]}）".into());
    };

    let mut out: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for item in arr {
        let id = item
            .get("id")
            .and_then(|x| x.as_str())
            .or_else(|| item.get("name").and_then(|x| x.as_str()));
        let Some(id) = id else { continue };
        let id = id.trim();
        if !id.is_empty() {
            out.insert(id.to_string());
        }
    }
    if out.is_empty() {
        return Err("模型列表为空（接口可达但没有可用模型）".into());
    }
    Ok(out.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openai_style_data_list() {
        let js = r#"{"object":"list","data":[{"id":"gpt-a","object":"model"},{"id":"gpt-b","object":"model"}]}"#;
        let got = parse_models_list(js).unwrap();
        assert_eq!(got, vec!["gpt-a", "gpt-b"]);
    }

    #[test]
    fn parses_models_wrapper_with_name_fallback() {
        let js = r#"{"models":[{"name":"glm-5.3-flash"},{"id":"deepseek-v4.1"}]}"#;
        let got = parse_models_list(js).unwrap();
        assert_eq!(got, vec!["deepseek-v4.1", "glm-5.3-flash"]);
    }

    #[test]
    fn parses_bare_array() {
        let js = r#"[{"id":"m2"},{"id":"m1"},{"id":"m2"}]"#;
        let got = parse_models_list(js).unwrap();
        assert_eq!(got, vec!["m1", "m2"], "去重 + 排序");
    }

    #[test]
    fn rejects_missing_fields_and_non_strings() {
        // 条目缺 id/name → 跳过；全跳过 → 报空。
        assert!(parse_models_list(r#"{"data":[{"object":"model"}]}"#).unwrap_err().contains("为空"));
        // 非字符串 id → 跳过。
        assert!(parse_models_list(r#"{"data":[{"id":42}]}"#).unwrap_err().contains("为空"));
    }

    #[test]
    fn rejects_garbage_and_wrong_shapes() {
        assert!(parse_models_list("not json").unwrap_err().contains("不是有效 JSON"));
        assert!(parse_models_list(r#"{"foo":1}"#).unwrap_err().contains("无法识别"));
        assert!(parse_models_list(r#"{"data":42}"#).unwrap_err().contains("无法识别"));
        assert!(parse_models_list("").unwrap_err().contains("不是有效 JSON"));
    }
}
