//! 投顾会话编排、流式事件广播、取消表与同日研报生成并发互斥。

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::core::advisor_context::{
    build_advisor_context, collect_recent_history_briefs_excluding, write_session_context_atomic,
    AdvisorContextInput,
};
use crate::core::advisor_profile::{
    append_message_at, create_session_at, delete_session_at, load_advisor_config_at,
    load_hot_skill, resolve_style_at, strip_markdown_frontmatter, update_session_external_id_at,
    BLINDSPOT_AUDIT_PROMPT, DAILY_REPORT_PROMPT,
};
#[cfg(test)]
use crate::core::advisor_profile::{
    get_session_at, list_messages_at, AdvisorConfig, AdvisorMessageRow, AdvisorSessionRow,
};
use crate::core::advisor_runtime::{
    run_advisor_turn, AdvisorRunMode, AdvisorRunRequest, AdvisorStreamEvent,
};
#[cfg(test)]
use crate::core::advisor_runtime::{AdvisorEngineId, AdvisorRunResult};
use crate::core::report::{
    compose_advisor_daily_report, ensure_advisor_disclaimer, generate_facts_markdown_for_snapshot,
    read_daily_report_in, resolve_manual_report_date, split_report_sections, write_report_files_in,
    DailyReportDoc, ReportMeta,
};
use crate::core::{app_prefs, data, signals, store};

type StreamBridge = Box<dyn Fn(&AdvisorStreamEvent) + Send + Sync>;

static STREAM_TX: OnceLock<broadcast::Sender<AdvisorStreamEvent>> = OnceLock::new();
static TAURI_BRIDGE: OnceLock<Mutex<Option<StreamBridge>>> = OnceLock::new();
static ACTIVE_REPORT_DATES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static ACTIVE_RUNS: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
static RUN_SEQ: AtomicU64 = AtomicU64::new(1);

fn stream_tx() -> &'static broadcast::Sender<AdvisorStreamEvent> {
    STREAM_TX.get_or_init(|| {
        let (tx, _rx) = broadcast::channel(256);
        tx
    })
}

fn tauri_bridge() -> &'static Mutex<Option<StreamBridge>> {
    TAURI_BRIDGE.get_or_init(|| Mutex::new(None))
}

fn active_report_dates() -> &'static Mutex<HashSet<String>> {
    ACTIVE_REPORT_DATES.get_or_init(|| Mutex::new(HashSet::new()))
}

fn active_runs() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    ACTIVE_RUNS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn next_run_id(prefix: &str) -> String {
    let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = chrono::Utc::now().timestamp_millis();
    format!("{prefix}-{ts:x}-{seq}")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GenerateAdvisorReportResult {
    pub doc: DailyReportDoc,
    pub meta: ReportMeta,
    pub session_id: String,
    pub run_id: String,
}

#[cfg(test)]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SendAdvisorMessageResult {
    pub session: AdvisorSessionRow,
    pub user_message: AdvisorMessageRow,
    pub assistant_message: AdvisorMessageRow,
    pub run_id: String,
    pub engine_id: String,
    pub degraded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub degraded_reason: Option<String>,
}

pub fn subscribe_stream() -> broadcast::Receiver<AdvisorStreamEvent> {
    stream_tx().subscribe()
}

pub fn publish_stream_event(event: AdvisorStreamEvent) {
    if let Ok(guard) = tauri_bridge().lock() {
        if let Some(ref bridge) = *guard {
            bridge(&event);
        }
    }
    let _ = stream_tx().send(event);
}

pub fn register_tauri_stream_bridge(bridge: StreamBridge) {
    if let Ok(mut guard) = tauri_bridge().lock() {
        *guard = Some(bridge);
    }
}

pub struct ReportDateGuard {
    date: String,
}

impl Drop for ReportDateGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = active_report_dates().lock() {
            set.remove(&self.date);
        }
    }
}

pub fn acquire_report_date_lock(date: &str) -> Result<ReportDateGuard, String> {
    let key = date.trim().to_string();
    let mut set = active_report_dates()
        .lock()
        .map_err(|_| "研报并发互斥锁已损坏".to_string())?;
    if !set.insert(key.clone()) {
        return Err(format!(
            "ADVISOR_REPORT_BUSY: {key} 的深度研报正在生成中，请等待完成或先点击「取消」"
        ));
    }
    Ok(ReportDateGuard { date: key })
}

pub fn register_active_run(run_id: &str) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut map) = active_runs().lock() {
        map.insert(run_id.to_string(), flag.clone());
    }
    flag
}

pub fn finish_active_run(run_id: &str) {
    if let Ok(mut map) = active_runs().lock() {
        map.remove(run_id);
    }
}

pub fn cancel_advisor_run(run_id: &str) -> bool {
    let Ok(map) = active_runs().lock() else {
        return false;
    };
    if let Some(flag) = map.get(run_id.trim()) {
        flag.store(true, Ordering::Relaxed);
        true
    } else {
        false
    }
}

struct ActiveRunGuard {
    run_id: String,
}

impl Drop for ActiveRunGuard {
    fn drop(&mut self) {
        finish_active_run(&self.run_id);
    }
}

pub(crate) fn build_system_instructions_at(
    data_dir: &Path,
    style_name: &str,
    style_body: &str,
    mode: AdvisorRunMode,
) -> String {
    let daily_body = load_hot_skill(data_dir, "daily-report", DAILY_REPORT_PROMPT);
    let blindspot_body = load_hot_skill(data_dir, "blindspot-audit", BLINDSPOT_AUDIT_PROMPT);
    let style_clean = strip_markdown_frontmatter(style_body).trim();
    match mode {
        AdvisorRunMode::DailyReport => format!(
            "{daily_body}\n\n{blindspot_body}\n\n## 当前顾问风格：{style_name}\n{style_clean}"
        ),
        AdvisorRunMode::Chat => format!(
            "你是「拾穗」本地私人证券分析师与投资顾问。请紧扣 context.json 中的客观持仓比例、市场事实与投资者画像回答用户追问；\
既有规则指标（温度/PE分位/技术观察）仅作 advisory_only 参考；不得编造未提供的数据，回答末尾保持理性边界提示（不构成投资建议）。\n\n{blindspot_body}\n\n## 当前顾问风格：{style_name}\n{style_clean}"
        ),
    }
}

#[cfg(test)]
fn build_system_instructions(style_name: &str, style_body: &str, mode: AdvisorRunMode) -> String {
    build_system_instructions_at(Path::new(""), style_name, style_body, mode)
}

pub(crate) fn compute_tech_views_best_effort(holdings: &[store::Holding]) -> Vec<signals::TechView> {
    let mut views = Vec::new();
    for h in holdings.iter().take(20) {
        let Some(symbol) = store::sina_symbol(&h.code) else {
            continue;
        };
        if let Ok(cached) = data::sina_kline(&symbol, 250) {
            let closes: Vec<f64> = cached.value.iter().map(|p| p.close).collect();
            if let Ok(tv) = signals::technical_observations(&h.code, &h.name, &closes) {
                views.push(tv);
            }
        }
    }
    views
}

/// 按北京时间精确到分钟格式化 OpenCode 会话标题，例如 `2026-12-26 15:10 每日研报 · 李大霄书籍稳健价值风`。
pub fn format_advisor_session_title(
    now_utc: chrono::DateTime<chrono::Utc>,
    style_name: &str,
) -> String {
    let cst = chrono::FixedOffset::east_opt(8 * 3600).expect("valid UTC+8 offset");
    let stamp = now_utc.with_timezone(&cst).format("%Y-%m-%d %H:%M");
    let style_clean = style_name.trim();
    if style_clean.is_empty() {
        format!("{stamp} 每日研报")
    } else {
        format!("{stamp} 每日研报 · {style_clean}")
    }
}

pub fn generate_advisor_daily_report_blocking(
    data_dir: &Path,
    date_id: Option<&str>,
    engine_id: Option<&str>,
    style_id: Option<&str>,
    model_id: Option<&str>,
    reasoning_effort: Option<&str>,
    run_id: Option<&str>,
) -> Result<GenerateAdvisorReportResult, String> {
    let rid = run_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| next_run_id("rep"));
    // 入口即注册取消守卫，确保拉取行情/底账阶段点击取消也能及时生效。
    let cancel = register_active_run(&rid);
    let _run_guard = ActiveRunGuard {
        run_id: rid.clone(),
    };

    let cfg = load_advisor_config_at(data_dir)?;
    let eff_engine = engine_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.default_engine_id.as_str())
        .to_string();
    let eff_style_id = style_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.default_style_id.as_str());
    let style = resolve_style_at(data_dir, eff_style_id)?;
    let engine_pref = cfg.engines.get(&eff_engine);
    let requested_model_clean = model_id.map(str::trim).filter(|s| !s.is_empty());
    let saved_model_clean = engine_pref
        .and_then(|p| p.selected_model.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let eff_model_id = requested_model_clean
        .or(saved_model_clean)
        .map(str::to_string);
    // 显式传入 "" 或 "default" 表示用户选择模型默认档位，不得复活旧 SQLite 里的 reasoning_effort；
    // 仅当调用方省略 reasoning_effort 且模型与已保存偏好一致（或未覆盖模型）时才沿用偏好。
    let eff_reasoning_effort = match reasoning_effort {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        None => {
            let same_model = requested_model_clean.is_none()
                || requested_model_clean == saved_model_clean;
            if same_model {
                engine_pref
                    .and_then(|p| p.reasoning_effort.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(str::to_string)
            } else {
                None
            }
        }
    };
    let session_title = format_advisor_session_title(chrono::Utc::now(), &style.name);

    publish_stream_event(AdvisorStreamEvent::stage(
        rid.clone(),
        None,
        "fetch_facts",
        "正在核验最新收盘行情与客观持仓底账…",
    ));

    let snap = data::fetch_market(false).map_err(|e| format!("拉取行情快照失败：{e:#}"))?;
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消本次深度研报生成".to_string());
    }
    let (target_date, based_on_latest) = resolve_manual_report_date(&snap.core_date, date_id)?;
    if !snap.core_date.trim().is_empty() && target_date != snap.core_date.trim() {
        return Err(format!(
            "所选日期 {target_date} 早于当前最新行情日 {}，为防止混入跨日快照已拒绝覆盖；请直接点击「生成深度研报」基于最新交易日生成",
            snap.core_date
        ));
    }
    let _date_guard = acquire_report_date_lock(&target_date)?;

    let reports_dir = data_dir.join("reports");
    let facts_md = match read_daily_report_in(&reports_dir, Some(&target_date)) {
        Ok(existing) => {
            let (_, _, existing_facts) = split_report_sections(&existing.content);
            existing_facts
        }
        Err(_) => generate_facts_markdown_for_snapshot(&target_date, &snap, data_dir)?,
    };
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消本次深度研报生成".to_string());
    }

    let holdings = store::load_holdings().unwrap_or_default();
    let codes: Vec<String> = holdings.iter().map(|h| h.code.clone()).collect();
    let quotes = data::holding_quotes(&codes, false);
    let tech_views = compute_tech_views_best_effort(&holdings);
    let history = collect_recent_history_briefs_excluding(&reports_dir, 5, Some(&target_date));

    let session = create_session_at(
        data_dir,
        Some(&target_date),
        &eff_engine,
        &style.id,
        &session_title,
    )?;
    let session_dir = data_dir.join("advisor_sessions").join(&session.id);

    let packet = build_advisor_context(AdvisorContextInput {
        report_date: Some(&target_date),
        snap: Some(&snap),
        holdings: &holdings,
        quotes: &quotes,
        tech_views: &tech_views,
        discipline: app_prefs::discipline(),
        config: &cfg,
        style: &style,
        history_briefs: history,
    });
    let context_path = write_session_context_atomic(&session_dir, &packet)?;

    let req = AdvisorRunRequest {
        run_id: rid.clone(),
        session_id: Some(session.id.clone()),
        engine_id: eff_engine.clone(),
        mode: AdvisorRunMode::DailyReport,
        user_prompt: format!(
            "请基于 {target_date} 客观快照与用户持仓比例，按「{}」风格撰写今日深度研报，务必包含「你可能没注意到的风险与反方视角」。",
            style.name
        ),
        system_instructions: build_system_instructions_at(
            data_dir,
            &style.name,
            &style.body,
            AdvisorRunMode::DailyReport,
        ),
        context_path,
        session_dir,
        external_session_id: None,
        model_id: eff_model_id.clone(),
        // 若用户显式选择默认档位，传 "default" 阻止运行时再次复活 engine_pref.reasoning_effort。
        reasoning_effort: eff_reasoning_effort
            .clone()
            .or_else(|| Some("default".to_string())),
        session_title: Some(session_title),
        allow_web_search: cfg.allow_web_search,
        timeout_secs: 360,
    };

    let run_res = match run_advisor_turn(data_dir, &cfg, req, cancel, publish_stream_event) {
        Ok(res) => res,
        Err(e) => {
            let _ = delete_session_at(data_dir, &session.id);
            return Err(e);
        }
    };
    if let Some(ref ext) = run_res.external_session_id {
        let _ = update_session_external_id_at(data_dir, &session.id, Some(ext));
    }

    let meta = ReportMeta {
        engine_id: run_res.engine_id.clone(),
        style_id: style.id.clone(),
        style_name: style.name.clone(),
        model_id: run_res.resolved_model_id.clone().or(eff_model_id),
        reasoning_effort: eff_reasoning_effort,
        session_id: Some(session.id.clone()),
        core_date: snap.core_date.clone(),
        generated_at: chrono::Utc::now().to_rfc3339(),
        degraded: run_res.degraded,
        degraded_reason: run_res.degraded_reason.clone(),
        based_on_latest_trading_day: based_on_latest,
    };
    let composed = compose_advisor_daily_report(&meta, &run_res.text, &facts_md);
    write_report_files_in(&reports_dir, &target_date, &composed)?;
    let _ = append_message_at(
        data_dir,
        &session.id,
        "assistant",
        &ensure_advisor_disclaimer(&run_res.text, &style.id),
        Some(&serde_json::to_string(&meta).unwrap_or_default()),
    );

    let doc = read_daily_report_in(&reports_dir, Some(&target_date))?;
    Ok(GenerateAdvisorReportResult {
        doc,
        meta,
        session_id: session.id,
        run_id: rid,
    })
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn send_advisor_message_inner<F>(
    data_dir: &Path,
    session_id: Option<&str>,
    report_date: Option<&str>,
    engine_id: Option<&str>,
    style_id: Option<&str>,
    content: &str,
    run_id: Option<&str>,
    snap: Option<&data::MarketSnapshot>,
    tech_views: &[signals::TechView],
    runner: F,
) -> Result<SendAdvisorMessageResult, String>
where
    F: FnOnce(
        &Path,
        &AdvisorConfig,
        AdvisorRunRequest,
        Arc<AtomicBool>,
    ) -> Result<AdvisorRunResult, String>,
{
    let question = content.trim();
    if question.is_empty() {
        return Err("追问内容不能为空".to_string());
    }
    let rid = run_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| next_run_id("chat"));
    let cfg = load_advisor_config_at(data_dir)?;

    let existing_session = match session_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(sid) => get_session_at(data_dir, sid)?,
        None => None,
    };
    let eff_engine = engine_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| existing_session.as_ref().map(|s| s.engine_id.as_str()))
        .unwrap_or(cfg.default_engine_id.as_str())
        .to_string();
    let eff_style_id = style_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| existing_session.as_ref().map(|s| s.style_id.as_str()))
        .unwrap_or(cfg.default_style_id.as_str());
    let style = resolve_style_at(data_dir, eff_style_id)?;

    // 在创建会话/落盘消息前先校验二级外部 CLI 风险确认，避免产生孤儿会话。
    if let Ok(eid) = AdvisorEngineId::parse(&eff_engine) {
        if matches!(eid, AdvisorEngineId::Omp | AdvisorEngineId::CustomCli)
            && !cfg
                .engines
                .get(eid.as_str())
                .map(|p| p.external_cli_risk_accepted)
                .unwrap_or(false)
        {
            return Err(format!(
                "ADVISOR_RISK_CONFIRM_REQUIRED: 引擎 {} 为外部 CLI，请在「设置 → 投顾引擎与画像」确认外部 CLI 风险提示后再启用",
                eid.as_str()
            ));
        }
    }

    let created_new = existing_session.is_none();
    let session = match existing_session {
        Some(found) => found,
        None => {
            let title: String = question.chars().take(24).collect();
            create_session_at(data_dir, report_date, &eff_engine, &style.id, &title)?
        }
    };

    let prev_messages = list_messages_at(data_dir, &session.id)?;

    let mut prompt_with_history = String::new();
    let recent: Vec<&AdvisorMessageRow> = prev_messages
        .iter()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if !recent.is_empty() {
        prompt_with_history.push_str("## 近期对话上下文\n");
        for m in recent {
            let role_label = if m.role == "user" { "投资者" } else { "投顾" };
            let snippet: String = m.content.chars().take(800).collect();
            prompt_with_history.push_str(&format!("- **{role_label}**：{snippet}\n"));
        }
        prompt_with_history.push('\n');
    }
    prompt_with_history.push_str(&format!("## 本轮追问\n{question}"));

    let holdings = store::load_holdings().unwrap_or_default();
    let codes: Vec<String> = holdings.iter().map(|h| h.code.clone()).collect();
    let quotes = if codes.is_empty() {
        Vec::new()
    } else {
        data::holding_quotes(&codes, false)
    };
    let history = collect_recent_history_briefs_excluding(&data_dir.join("reports"), 5, None);
    let packet = build_advisor_context(AdvisorContextInput {
        report_date: report_date.or(session.report_date.as_deref()),
        snap,
        holdings: &holdings,
        quotes: &quotes,
        tech_views,
        discipline: app_prefs::discipline(),
        config: &cfg,
        style: &style,
        history_briefs: history,
    });
    let session_dir = data_dir.join("advisor_sessions").join(&session.id);
    let context_path = write_session_context_atomic(&session_dir, &packet)?;

    let cancel = register_active_run(&rid);
    let _run_guard = ActiveRunGuard {
        run_id: rid.clone(),
    };
    let req = AdvisorRunRequest {
        run_id: rid.clone(),
        session_id: Some(session.id.clone()),
        engine_id: eff_engine.clone(),
        mode: AdvisorRunMode::Chat,
        user_prompt: prompt_with_history,
        system_instructions: build_system_instructions_at(
            data_dir,
            &style.name,
            &style.body,
            AdvisorRunMode::Chat,
        ),
        context_path,
        session_dir,
        external_session_id: session.external_session_id.clone(),
        model_id: None,
        reasoning_effort: None,
        session_title: None,
        allow_web_search: cfg.allow_web_search,
        timeout_secs: 150,
    };

    let run_res = match runner(data_dir, &cfg, req, cancel) {
        Ok(res) => res,
        Err(e) => {
            if created_new {
                let _ = delete_session_at(data_dir, &session.id);
            }
            return Err(e);
        }
    };
    if let Some(ref ext) = run_res.external_session_id {
        let _ = update_session_external_id_at(data_dir, &session.id, Some(ext));
    }
    let user_message = append_message_at(data_dir, &session.id, "user", question, None)?;
    let guarded_reply = ensure_advisor_disclaimer(&run_res.text, &style.id);
    let meta_json = serde_json::json!({
        "engine_id": run_res.engine_id,
        "style_id": style.id,
        "degraded": run_res.degraded,
        "degraded_reason": run_res.degraded_reason,
    })
    .to_string();
    let assistant_message = append_message_at(
        data_dir,
        &session.id,
        "assistant",
        &guarded_reply,
        Some(&meta_json),
    )?;
    let refreshed_session = get_session_at(data_dir, &session.id)?.unwrap_or(session);

    Ok(SendAdvisorMessageResult {
        session: refreshed_session,
        user_message,
        assistant_message,
        run_id: rid,
        engine_id: run_res.engine_id,
        degraded: run_res.degraded,
        degraded_reason: run_res.degraded_reason,
    })
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn send_advisor_message_with_runner<F>(
    data_dir: &Path,
    session_id: Option<&str>,
    report_date: Option<&str>,
    engine_id: Option<&str>,
    style_id: Option<&str>,
    content: &str,
    run_id: Option<&str>,
    runner: F,
) -> Result<SendAdvisorMessageResult, String>
where
    F: FnOnce(
        &Path,
        &AdvisorConfig,
        AdvisorRunRequest,
        Arc<AtomicBool>,
    ) -> Result<AdvisorRunResult, String>,
{
    send_advisor_message_inner(
        data_dir,
        session_id,
        report_date,
        engine_id,
        style_id,
        content,
        run_id,
        None,
        &[],
        runner,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-tmp")
                .join(format!("advisor-sess-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn build_system_instructions_strips_skill_yaml_frontmatter_so_cli_never_sees_leading_dashes() {
        let sys = build_system_instructions("李大霄风", "---\nname: x\n---\n# 正文", AdvisorRunMode::DailyReport);
        assert!(
            !sys.trim_start().starts_with('-'),
            "系统指令不得以连字符开头，否则会被外部 CLI 误判为 flag：{sys}"
        );
        assert!(sys.contains("# 拾穗每日深度研报生成规范"));
        assert!(!sys.contains("name: shisui-daily-report"));
    }

    #[test]
    fn same_date_report_generation_rejects_concurrent_overlap() {
        let g1 = acquire_report_date_lock("2026-12-25").expect("first lock succeeds");
        let err = acquire_report_date_lock("2026-12-25")
            .err()
            .expect("second overlapping lock must fail");
        assert!(err.contains("ADVISOR_REPORT_BUSY"), "应返回忙态码：{err}");
        drop(g1);
        let _g2 = acquire_report_date_lock("2026-12-25").expect("lock available after drop");
    }

    #[test]
    fn send_advisor_message_persists_user_and_assistant_turns_and_supports_cancel() {
        let tmp = Scratch::new("chat-persist");
        let res = send_advisor_message_with_runner(
            &tmp.0,
            None,
            Some("2026-12-25"),
            Some("opencode"),
            Some("lidaxiao-value"),
            "我这组合回撤风险大吗？",
            Some("run-chat-1"),
            |_dir, _cfg, req, _cancel| {
                assert!(req.context_path.exists());
                Ok(AdvisorRunResult {
                    text: "核心宽基估值适中，但单一行业偏重，建议关注分散与纪律。".to_string(),
                    engine_id: "opencode".to_string(),
                    degraded: false,
                    degraded_reason: None,
                    external_session_id: Some("ext-1".to_string()),
                    resolved_model_id: None,
                })
            },
        )
        .expect("send message succeeds");

        assert_eq!(res.user_message.role, "user");
        assert_eq!(res.assistant_message.role, "assistant");
        assert!(res.assistant_message.content.contains("不构成投资建议"));

        let msgs = list_messages_at(&tmp.0, &res.session.id).expect("list messages");
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[1].role, "assistant");

        let flag = register_active_run("run-cancel-1");
        assert!(!flag.load(Ordering::Relaxed));
        assert!(cancel_advisor_run("run-cancel-1"));
        assert!(flag.load(Ordering::Relaxed));
        finish_active_run("run-cancel-1");
        assert!(!cancel_advisor_run("run-cancel-1"));
    }

    #[test]
    fn failed_chat_runner_does_not_leave_orphan_session_or_user_message() {
        let tmp = Scratch::new("chat-no-orphan");
        let err = send_advisor_message_with_runner(
            &tmp.0,
            None,
            None,
            Some("opencode"),
            Some("lidaxiao-value"),
            "这次会失败",
            Some("run-fail-1"),
            |_dir, _cfg, _req, _cancel| Err("模拟失败".to_string()),
        )
        .unwrap_err();
        assert!(err.contains("模拟失败"));
        let sessions = crate::core::advisor_profile::list_sessions_at(&tmp.0, None).unwrap();
        assert!(sessions.is_empty(), "失败的新建会话不应留下孤儿会话：{sessions:?}");
    }

    #[test]
    fn advisor_session_title_formats_beijing_time_to_minute() {
        let utc = chrono::DateTime::parse_from_rfc3339("2026-12-26T07:05:42Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        assert_eq!(
            format_advisor_session_title(utc, "李大霄书籍稳健价值风"),
            "2026-12-26 15:05 每日研报 · 李大霄书籍稳健价值风"
        );
        assert_eq!(format_advisor_session_title(utc, "  "), "2026-12-26 15:05 每日研报");
    }
}
