//! 应用偏好（%APPDATA%\ashare-quant\app_prefs.json）。
//!
//! 目前只保存「点 X 后退出还是缩小到托盘」的关闭行为；读取失败不阻塞启动，
//! 下次点 X 会重新询问。写入走 store::write_atomic（临时文件 + rename）。
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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

/// 可选第三方高稳定数据源 Token（预留：未配置时 100% 走免费多源 + 本地 SQLite 底库）。
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DataSourceTokens {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tushare_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lixinger_token: Option<String>,
}

/// 面向前端的脱敏视图：绝不向前端或日志透出原始 Token。
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DataSourceTokensView {
    pub has_tushare_token: bool,
    pub has_lixinger_token: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct AppPrefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    close_action: Option<CloseAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discipline: Option<DisciplinePrefs>,
    /// 启动时最小化到托盘（不弹主窗口）；serde default 保证旧文件缺省为 false。
    #[serde(default)]
    start_hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data_tokens: Option<DataSourceTokens>,
}

fn prefs_path() -> PathBuf {
    super::store::data_dir().join("app_prefs.json")
}

/// B4：同一偏好文件的所有写入共用一把进程内锁，覆盖「读取—修改—写回」全程。
/// 测试通过路径注入调用同一把锁；生产入口也走这里。
static PREFS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_prefs() -> std::sync::MutexGuard<'static, ()> {
    PREFS_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// 严格读取应用偏好：仅文件不存在时返回默认值；损坏或 I/O 错误直接报错，禁止后续写入静默覆写原文件。
fn try_load_from(path: &Path) -> Result<AppPrefs, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("应用偏好文件损坏（{}），拒绝覆写：{e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppPrefs::default()),
        Err(e) => Err(format!("读取应用偏好失败（{}），拒绝覆写：{e}", path.display())),
    }
}

/// B4：路径可注入的只读获取（损坏时回退默认值，仅用于展示，不用于回写）。
fn load_from(path: &Path) -> AppPrefs {
    try_load_from(path).unwrap_or_default()
}

fn load() -> AppPrefs {
    load_from(&prefs_path())
}

fn save_to(path: &Path, prefs: &AppPrefs) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(prefs)
        .map_err(|e| format!("序列化应用偏好失败：{e}"))?;
    super::store::write_atomic(path, &data)
        .map_err(|e| format!("写入应用偏好失败：{e:#}"))
}

/// 当前关闭行为；None 表示未选择，下次点 X 仍会询问。
pub fn close_action() -> Option<CloseAction> {
    load().close_action
}

/// 当前资金纪律确认（未存盘 → 全部未确认）。
pub fn discipline() -> DisciplinePrefs {
    load().discipline.unwrap_or_default()
}

/// B4：按字段读改写——每次确认都基于磁盘上最新的一份完整偏好，只改
/// 一个纪律字段后整体原子落盘。前端不再拿旧整份快照回写，避免两次
/// 确认互相覆盖；与 close_action 共用文件时也不丢对方字段。
fn set_discipline_field_in(
    path: &Path,
    field: &str,
    value: bool,
) -> Result<DisciplinePrefs, String> {
    let _guard = lock_prefs();
    let mut all = try_load_from(path)?;
    let mut d = all.discipline.unwrap_or_default();
    match field.trim() {
        "surplus_confirmed" => d.surplus_confirmed = Some(value),
        "no_leverage" => d.no_leverage = Some(value),
        "understandable" => d.understandable = Some(value),
        "risk_budget" => d.risk_budget = Some(value),
        _ => {
            return Err(format!(
                "纪律字段无效：{field}（只能是 surplus_confirmed / no_leverage / understandable / risk_budget）"
            ))
        }
    }
    all.discipline = Some(d);
    save_to(path, &all)?;
    Ok(d)
}

/// 按字段保存资金纪律确认（write_atomic 原子替换整份文件）。
pub fn set_discipline_field(field: &str, value: bool) -> Result<DisciplinePrefs, String> {
    set_discipline_field_in(&prefs_path(), field, value)
}

fn set_close_action_in(path: &Path, action: Option<CloseAction>) -> Result<(), String> {
    let _guard = lock_prefs();
    let mut all = try_load_from(path)?;
    all.close_action = action;
    save_to(path, &all)
}

pub fn set_close_action(action: Option<CloseAction>) -> Result<(), String> {
    set_close_action_in(&prefs_path(), action)
}

/// 启动时是否最小化到托盘（读偏好；旧文件缺省 false）。
pub fn start_hidden() -> bool {
    load().start_hidden
}

/// 设置「启动时最小化到托盘」；读改写 + 原子落盘，与关闭偏好互不覆盖。
pub fn set_start_hidden(value: bool) -> Result<(), String> {
    let _guard = lock_prefs();
    let mut all = try_load_from(&prefs_path())?;
    all.start_hidden = value;
    save_to(&prefs_path(), &all)
}

fn redacted_tokens_view(tokens: Option<&DataSourceTokens>) -> DataSourceTokensView {
    DataSourceTokensView {
        has_tushare_token: tokens
            .and_then(|t| t.tushare_token.as_deref())
            .is_some_and(|s| !s.trim().is_empty()),
        has_lixinger_token: tokens
            .and_then(|t| t.lixinger_token.as_deref())
            .is_some_and(|s| !s.trim().is_empty()),
    }
}

pub fn data_tokens_view_in(path: &Path) -> DataSourceTokensView {
    let all = load_from(path);
    redacted_tokens_view(all.data_tokens.as_ref())
}

pub fn data_tokens_view() -> DataSourceTokensView {
    data_tokens_view_in(&prefs_path())
}

pub fn set_data_token_in(
    path: &Path,
    provider: &str,
    token: &str,
) -> Result<DataSourceTokensView, String> {
    let _guard = lock_prefs();
    let mut all = try_load_from(path)?;
    let mut tokens = all.data_tokens.unwrap_or_default();
    let cleaned = token.trim();
    let val = (!cleaned.is_empty()).then(|| cleaned.to_string());
    match provider.trim().to_ascii_lowercase().as_str() {
        "tushare" => tokens.tushare_token = val,
        "lixinger" => tokens.lixinger_token = val,
        other => {
            return Err(format!(
                "不支持的数据源 Token 提供商：{other}（仅支持 tushare / lixinger）"
            ));
        }
    }
    all.data_tokens = if tokens.tushare_token.is_none() && tokens.lixinger_token.is_none() {
        None
    } else {
        Some(tokens)
    };
    save_to(path, &all)?;
    Ok(redacted_tokens_view(all.data_tokens.as_ref()))
}

pub fn set_data_token(provider: &str, token: &str) -> Result<DataSourceTokensView, String> {
    set_data_token_in(&prefs_path(), provider, token)
}

/// 内部路由层读取已配置的可选数据源 Token（不向前端返回）。
pub(crate) fn raw_data_token_in(path: &Path, provider: &str) -> Option<String> {
    let tokens = load_from(path).data_tokens?;
    let val = match provider.trim().to_ascii_lowercase().as_str() {
        "tushare" => tokens.tushare_token,
        "lixinger" => tokens.lixinger_token,
        _ => None,
    }?;
    let trimmed = val.trim().to_string();
    (!trimmed.is_empty()).then_some(trimmed)
}

pub(crate) fn raw_data_token(provider: &str) -> Option<String> {
    raw_data_token_in(&prefs_path(), provider)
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
            start_hidden: false,
            data_tokens: None,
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

    /* ---------- B4：按字段读改写（路径注入测试） ---------- */

    fn temp_prefs_path(tag: &str) -> PathBuf {
        // 写盘落在 target 内（仓库内可写目录），不依赖用户 %TEMP% 权限。
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("app-prefs-b4-tests");
        let _ = std::fs::create_dir_all(&dir);
        dir.join(format!("{tag}-{}.json", std::process::id()))
    }

    /// 挂起第一次保存后连续确认「余钱」和「不杠杆」：两次按字段写都基于
    /// 磁盘最新内容，最终两项都在（旧的整份快照回写会丢掉先写的一项）。
    #[test]
    fn sequential_field_writes_persist_both_fields() {
        let path = temp_prefs_path("seq-two-fields");
        let _ = std::fs::remove_file(&path);

        let d1 = set_discipline_field_in(&path, "surplus_confirmed", true).unwrap();
        assert_eq!(d1.surplus_confirmed, Some(true));
        assert_eq!(d1.no_leverage, None);

        let d2 = set_discipline_field_in(&path, "no_leverage", true).unwrap();
        assert_eq!(d2.surplus_confirmed, Some(true), "先确认的字段不得被覆盖丢失");
        assert_eq!(d2.no_leverage, Some(true));

        let back = load_from(&path);
        let d = back.discipline.unwrap();
        assert_eq!(d.surplus_confirmed, Some(true));
        assert_eq!(d.no_leverage, Some(true));
        let _ = std::fs::remove_file(&path);
    }

    /// 与关闭偏好共用同一文件：纪律字段写入不丢 close_action，反之亦然。
    #[test]
    fn close_action_and_discipline_coexist_in_same_file() {
        let path = temp_prefs_path("coexist");
        let _ = std::fs::remove_file(&path);

        set_close_action_in(&path, Some(CloseAction::Tray)).unwrap();
        set_discipline_field_in(&path, "risk_budget", true).unwrap();

        let back = load_from(&path);
        assert_eq!(back.close_action, Some(CloseAction::Tray), "纪律写入不得丢关闭偏好");
        assert_eq!(back.discipline.unwrap().risk_budget, Some(true));

        // 反向：再改关闭偏好，纪律确认仍在。
        set_close_action_in(&path, Some(CloseAction::Exit)).unwrap();
        let back2 = load_from(&path);
        assert_eq!(back2.close_action, Some(CloseAction::Exit));
        assert_eq!(back2.discipline.unwrap().risk_budget, Some(true));
        let _ = std::fs::remove_file(&path);
    }

    /// 明确否（Some(false)）是事实，后续写字段不得把它抹回未确认。
    #[test]
    fn explicit_false_survives_other_field_writes() {
        let path = temp_prefs_path("explicit-false");
        let _ = std::fs::remove_file(&path);

        set_discipline_field_in(&path, "understandable", false).unwrap();
        set_discipline_field_in(&path, "surplus_confirmed", true).unwrap();

        let d = load_from(&path).discipline.unwrap();
        assert_eq!(d.understandable, Some(false));
        assert_eq!(d.surplus_confirmed, Some(true));
        let _ = std::fs::remove_file(&path);
    }

    /// 无效字段报错且不写盘（三态语义不被脏数据破坏）。
    #[test]
    fn invalid_discipline_field_is_rejected_and_file_unchanged() {
        let path = temp_prefs_path("invalid-field");
        let _ = std::fs::remove_file(&path);

        set_discipline_field_in(&path, "surplus_confirmed", true).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();

        let err = set_discipline_field_in(&path, "leverage_ok", true).unwrap_err();
        assert!(err.contains("纪律字段无效"), "{err}");
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(before, after, "失败写入不得改动文件");

        // 无字段名/空白也拒绝。
        assert!(set_discipline_field_in(&path, "", true).is_err());
        assert!(set_discipline_field_in(&path, "  no_leverage  ", true).is_ok());
        let _ = std::fs::remove_file(&path);
    }

    /// 「启动时最小化到托盘」roundtrip，且与关闭偏好/纪律字段共存不互删。
    #[test]
    fn start_hidden_roundtrip_and_coexists() {
        let path = temp_prefs_path("start-hidden");
        let _ = std::fs::remove_file(&path);

        // 旧文件（无该字段）缺省 false。
        std::fs::write(&path, "{}").unwrap();
        assert!(!load_from(&path).start_hidden);

        set_close_action_in(&path, Some(CloseAction::Tray)).unwrap();
        {
            let mut all = load_from(&path);
            all.start_hidden = true;
            save_to(&path, &all).unwrap();
        }
        set_discipline_field_in(&path, "risk_budget", true).unwrap();

        let back = load_from(&path);
        assert!(back.start_hidden, "写入后为 true");
        assert_eq!(back.close_action, Some(CloseAction::Tray), "关闭偏好不丢");
        assert_eq!(back.discipline.unwrap().risk_budget, Some(true), "纪律字段不丢");
        let _ = std::fs::remove_file(&path);
    }

    /// 其中一次保存失败：返回明确错误，磁盘保持上一次成功状态（前端
    /// 显示「保存失败」后重开页面读到的是旧值，不出现半份确认）。
    #[test]
    fn failed_field_write_returns_error_and_keeps_last_good_state() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("app-prefs-b4-tests");
        let _ = std::fs::create_dir_all(&dir);
        let path = temp_prefs_path("fail-then-good");
        let _ = std::fs::remove_file(&path);

        set_discipline_field_in(&path, "surplus_confirmed", true).unwrap();

        // 用一个普通文件冒充父目录，让后续 create_dir_all 必败。
        let blocker = dir.join(format!("blocked-parent-{}", std::process::id()));
        std::fs::write(&blocker, b"not a directory").unwrap();
        let blocked_path = blocker.join("prefs.json");
        let err = set_discipline_field_in(&blocked_path, "no_leverage", true).unwrap_err();
        assert!(err.contains("写入应用偏好失败"), "{err}");

        // 上一次成功状态仍完整可读。
        let d = load_from(&path).discipline.unwrap();
        assert_eq!(d.surplus_confirmed, Some(true));
        assert_eq!(d.no_leverage, None);

        let _ = std::fs::remove_file(&blocker);
        let _ = std::fs::remove_file(&path);
    }

    /// B4 反例：两项纪律同时保存。使用可控并发屏障让两个线程同时进入
    /// 生产读改写路径；锁必须覆盖读取—修改—写回，最终两个字段都留存。
    #[test]
    fn concurrent_discipline_writes_share_read_modify_write_scope() {
        use std::sync::{Arc, Barrier};
        for round in 0..30 {
            let path = temp_prefs_path(&format!("concurrent-two-{round}"));
            let _ = std::fs::remove_file(&path);
            let barrier = Arc::new(Barrier::new(2));
            let p1 = path.clone();
            let p2 = path.clone();
            let b1 = barrier.clone();
            let b2 = barrier.clone();
            std::thread::scope(|s| {
                s.spawn(move || {
                    b1.wait();
                    set_discipline_field_in(&p1, "surplus_confirmed", true).unwrap();
                });
                s.spawn(move || {
                    b2.wait();
                    set_discipline_field_in(&p2, "no_leverage", true).unwrap();
                });
            });
            let d = load_from(&path).discipline.unwrap();
            assert_eq!(d.surplus_confirmed, Some(true), "round {round}: 余钱丢失");
            assert_eq!(d.no_leverage, Some(true), "round {round}: 不杠杆丢失");
            let _ = std::fs::remove_file(&path);
        }
    }

    /// B4：纪律确认与关闭偏好同时写同一文件，互不覆盖。
    #[test]
    fn concurrent_discipline_and_close_pref_share_the_same_scope() {
        use std::sync::{Arc, Barrier};
        for round in 0..20 {
            let path = temp_prefs_path(&format!("concurrent-close-{round}"));
            let _ = std::fs::remove_file(&path);
            let barrier = Arc::new(Barrier::new(2));
            let p1 = path.clone();
            let p2 = path.clone();
            let b1 = barrier.clone();
            let b2 = barrier.clone();
            std::thread::scope(|s| {
                s.spawn(move || {
                    b1.wait();
                    set_discipline_field_in(&p1, "risk_budget", true).unwrap();
                });
                s.spawn(move || {
                    b2.wait();
                    set_close_action_in(&p2, Some(CloseAction::Exit)).unwrap();
                });
            });
            let back = load_from(&path);
            assert_eq!(back.close_action, Some(CloseAction::Exit), "round {round}: 关闭偏好丢失");
            assert_eq!(back.discipline.unwrap().risk_budget, Some(true), "round {round}: 纪律丢失");
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn data_tokens_roundtrip_and_redacted_view_never_leaks_secret() {
        let path = temp_prefs_path("data-tokens");
        let _ = std::fs::remove_file(&path);

        assert_eq!(data_tokens_view_in(&path), DataSourceTokensView::default());
        let view = set_data_token_in(&path, "tushare", "ts-secret-123").unwrap();
        assert!(view.has_tushare_token);
        assert!(!view.has_lixinger_token);
        let serialized = serde_json::to_string(&view).unwrap();
        assert!(!serialized.contains("ts-secret-123"));
        assert_eq!(raw_data_token_in(&path, "tushare").as_deref(), Some("ts-secret-123"));

        let view2 = set_data_token_in(&path, "tushare", "").unwrap();
        assert!(!view2.has_tushare_token);
        assert!(raw_data_token_in(&path, "tushare").is_none());
        let _ = std::fs::remove_file(&path);
    }
}
