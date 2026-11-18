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

/// 资金纪律本地确认（1.2.14）：由用户逐项确认，不读取银行账户、不推断现金。
/// `None` = 尚未确认；`Some(false)` = 明确否；`Some(true)` = 明确确认。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisciplinePrefs {
    /// 余钱：30–50 年不用且能承受波动。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surplus_confirmed: Option<bool>,
    /// 不杠杆。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_leverage: Option<bool>,
    /// 能理解所持标的。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub understandable: Option<bool>,
    /// 已设定风险预算（回撤上限等）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_budget: Option<bool>,
}

impl DisciplinePrefs {
    /// 未确认项的复核清单（研究优先状态的缺口呈现）。
    pub fn open_items(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.surplus_confirmed != Some(true) {
            out.push("余钱（30–50 年不用且能承受波动）未确认");
        }
        if self.no_leverage != Some(true) {
            out.push("不杠杆未确认");
        }
        if self.understandable != Some(true) {
            out.push("「能理解所持标的」未确认");
        }
        if self.risk_budget != Some(true) {
            out.push("风险预算未确认");
        }
        out
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct AppPrefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    close_action: Option<CloseAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discipline: Option<DisciplinePrefs>,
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

/// 当前资金纪律确认（未存盘 → 全部未确认）。
pub fn discipline() -> DisciplinePrefs {
    load().discipline.unwrap_or_default()
}

/// 保存资金纪律确认；write_atomic 原子替换。
pub fn set_discipline(prefs: &DisciplinePrefs) -> Result<(), String> {
    let mut all = load();
    all.discipline = Some(*prefs);
    let data = serde_json::to_vec_pretty(&all)
        .map_err(|e| format!("序列化应用偏好失败：{e}"))?;
    super::store::write_atomic(&prefs_path(), &data)
        .map_err(|e| format!("写入应用偏好失败：{e:#}"))
}

pub fn set_close_action(action: Option<CloseAction>) -> Result<(), String> {
    let prefs = AppPrefs {
        close_action: action,
        discipline: load().discipline,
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

    /// 1.2.14：资金纪律纯逻辑（确认矩阵 + 复核清单）。
    #[test]
    fn discipline_confirmation_matrix_and_open_items() {
        let partial = DisciplinePrefs {
            surplus_confirmed: Some(true),
            no_leverage: Some(true),
            understandable: Some(false),
            risk_budget: None,
        };
        assert!(!partial.open_items().is_empty());
        let open = partial.open_items();
        assert!(open.iter().any(|s| s.contains("能理解")), "{open:?}");
        assert!(open.iter().any(|s| s.contains("风险预算")), "{open:?}");

        let full = DisciplinePrefs {
            surplus_confirmed: Some(true),
            no_leverage: Some(true),
            understandable: Some(true),
            risk_budget: Some(true),
        };
        assert!(full.open_items().is_empty());

        let empty = DisciplinePrefs::default();
        assert_eq!(empty.open_items().len(), 4);
    }

    /// 纪律偏好随 AppPrefs 序列化 roundtrip（旧文件缺省为 None）。
    #[test]
    fn discipline_serializes_inside_app_prefs() {
        let prefs = AppPrefs {
            close_action: None,
            discipline: Some(DisciplinePrefs {
                surplus_confirmed: Some(true),
                no_leverage: Some(false),
                understandable: None,
                risk_budget: None,
            }),
        };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: AppPrefs = serde_json::from_str(&text).unwrap();
        let d = back.discipline.unwrap();
        assert_eq!(d.surplus_confirmed, Some(true));
        assert_eq!(d.no_leverage, Some(false));

        // 旧版本文件（无 discipline 字段）可反序列化且纪律为默认未确认。
        let old: AppPrefs = serde_json::from_str("{}").unwrap();
        assert!(old.discipline.is_none());
    }
}
