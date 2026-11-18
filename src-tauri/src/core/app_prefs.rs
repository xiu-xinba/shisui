//! 应用偏好（%APPDATA%\ashare-quant\app_prefs.json）。
//!
//! 目前只保存「点 X 后退出还是缩小到托盘」的关闭行为；读取失败不阻塞启动，
//! 下次点 X 会重新询问。写入走 store::write_atomic（临时文件 + rename）。
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseAction {
    Exit,
    Tray,
}

impl CloseAction {
    pub fn parse(value: &str) -> Result<Option<Self>, String> {
        match value.trim() {
            "ask" | "" => Ok(None),
            "exit" => Ok(Some(Self::Exit)),
            "tray" => Ok(Some(Self::Tray)),
            _ => Err("关闭行为无效，只能是 ask / exit / tray".to_string()),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct AppPrefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    close_action: Option<CloseAction>,
}

fn prefs_path() -> PathBuf {
    super::store::data_dir().join("app_prefs.json")
}

fn load() -> AppPrefs {
    match std::fs::read_to_string(prefs_path()) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => AppPrefs::default(),
    }
}

/// 当前关闭行为；None 表示未选择，下次点 X 仍会询问。
pub fn close_action() -> Option<CloseAction> {
    load().close_action
}

pub fn set_close_action(action: Option<CloseAction>) -> Result<(), String> {
    let prefs = AppPrefs {
        close_action: action,
    };
    let data = serde_json::to_vec_pretty(&prefs)
        .map_err(|e| format!("序列化应用偏好失败：{e}"))?;
    super::store::write_atomic(&prefs_path(), &data)
        .map_err(|e| format!("写入应用偏好失败：{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_action_parse_accepts_known_values() {
        assert_eq!(CloseAction::parse("exit"), Ok(Some(CloseAction::Exit)));
        assert_eq!(CloseAction::parse(" tray "), Ok(Some(CloseAction::Tray)));
        assert_eq!(CloseAction::parse("ask"), Ok(None));
        assert_eq!(CloseAction::parse(""), Ok(None));
        assert!(CloseAction::parse("minimize").is_err());
    }

    #[test]
    fn close_action_serializes_as_lowercase() {
        let exit = serde_json::to_string(&CloseAction::Exit).expect("serialize exit");
        let tray = serde_json::to_string(&CloseAction::Tray).expect("serialize tray");
        assert_eq!(exit, "\"exit\"");
        assert_eq!(tray, "\"tray\"");
    }
}
