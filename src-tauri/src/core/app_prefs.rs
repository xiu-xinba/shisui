//! 应用偏好（%APPDATA%\ashare-quant\app_prefs.json）。
//!
//! 目前只保存「点 X 后退出还是缩小到托盘」的关闭行为；读取失败不阻塞启动，
//! 下次点 X 会重新询问。写入使用同目录临时文件 + rename 原子替换。
use serde::{Deserialize, Serialize};
use std::io::Write;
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
    let dir = super::store::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建应用数据目录失败：{e}"))?;
    let prefs = AppPrefs {
        close_action: action,
    };
    let data = serde_json::to_vec_pretty(&prefs)
        .map_err(|e| format!("序列化应用偏好失败：{e}"))?;
    let path = prefs_path();
    let tmp = dir.join("app_prefs.json.tmp");
    let written = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&data)?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("写入应用偏好失败：{e}"));
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("写入应用偏好失败：{e}"));
    }
    Ok(())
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
