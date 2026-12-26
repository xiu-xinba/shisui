//! 无界面命令行入口：`--serve` / `--report` / `--compass-walkforward` /
//! `--ai-test` / `--quota-test` / `--version-info`。
//!
//! 这些模式在初始化 Tauri/WebView 之前处理；`main` 只保留一个调用点，
//! 参数解析与分支集中在本模块，行为与拆分前一致。

use crate::core;
use crate::serve;

/// 计划任务模式与 `--report` 共用的报告状态目录。
fn reports_dir() -> std::path::PathBuf {
    core::store::data_dir().join("reports")
}

/// 成功状态：写 last_run.txt，并删除旧的 last_error.txt。
/// 状态写入失败只返回 io::Error，由调用方忽略，不掩盖报告本身的错误。
/// `note` 用于把“日历未知/按工作日兜底”等说明一并写入最近运行记录。
pub(crate) fn record_report_success_in(
    dir: &std::path::Path,
    path: &std::path::Path,
    note: Option<&str>,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let run_path = dir.join("last_run.txt");
    let text = match note {
        Some(note) => format!("OK {}（{note}）", path.display()),
        None => format!("OK {}", path.display()),
    };
    if let Err(e) = core::store::write_atomic(&run_path, text.as_bytes()) {
        return Err(std::io::Error::other(format!("{e:#}")));
    }
    let _ = std::fs::remove_file(dir.join("last_error.txt"));
    Ok(())
}

pub(crate) fn record_report_success(
    path: &std::path::Path,
    note: Option<&str>,
) -> std::io::Result<()> {
    record_report_success_in(&reports_dir(), path, note)
}

/// 失败状态：写 last_error.txt，并删除旧的 last_run.txt。
/// 即使 last_error.txt 写不进去，也要清掉旧的“成功”标记，避免状态页继续显示成功。
pub(crate) fn record_report_failure_in(
    dir: &std::path::Path,
    message: &str,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let written = core::store::write_atomic(&dir.join("last_error.txt"), message.as_bytes())
        .map_err(|e| std::io::Error::other(format!("{e:#}")));
    let _ = std::fs::remove_file(dir.join("last_run.txt"));
    written
}

pub(crate) fn record_report_failure(message: &str) -> std::io::Result<()> {
    record_report_failure_in(&reports_dir(), message)
}

fn panic_payload_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "未知 panic".to_string()
    }
}

/// 计划任务可选的深度投顾附加钩子：默认关闭；开启后在 180s 内尝试把深度投顾段合入当日报告，
/// 任何失败只返回降级备注，绝不覆盖/破坏已落盘的客观底账，也不影响 `--report` 退出码 0。
fn maybe_enrich_scheduled_report(
    report_path: &std::path::Path,
    target_date: chrono::NaiveDate,
) -> Option<String> {
    let data_dir = core::store::data_dir();
    let cfg = match core::advisor_profile::load_advisor_config_at(&data_dir) {
        Ok(c) => c,
        Err(_) => return None,
    };
    if !cfg.scheduled_task_use_advisor {
        return None;
    }
    let raw_facts = match std::fs::read_to_string(report_path) {
        Ok(s) => s,
        Err(e) => return Some(format!("深度投顾降级（读取底账失败：{e}），已保留客观底账")),
    };
    let (_, _, facts_md) = core::report::split_report_sections(&raw_facts);
    let style = match core::advisor_profile::resolve_style_at(&data_dir, &cfg.default_style_id) {
        Ok(s) => s,
        Err(e) => return Some(format!("深度投顾降级（读取风格失败：{e}），已保留客观底账")),
    };
    let date_str = target_date.format("%Y-%m-%d").to_string();
    let holdings = core::store::load_holdings().unwrap_or_default();
    let codes: Vec<String> = holdings.iter().map(|h| h.code.clone()).collect();
    let quotes = core::data::holding_quotes(&codes, false);
    let tech_views = core::advisor_session::compute_tech_views_best_effort(&holdings);
    let snap = core::data::fetch_market(false).ok();
    let history = core::advisor_context::collect_recent_history_briefs_excluding(
        &data_dir.join("reports"),
        5,
        Some(&date_str),
    );
    let packet = core::advisor_context::build_advisor_context(
        core::advisor_context::AdvisorContextInput {
            report_date: Some(&date_str),
            snap: snap.as_ref(),
            holdings: &holdings,
            quotes: &quotes,
            tech_views: &tech_views,
            discipline: core::app_prefs::discipline(),
            config: &cfg,
            style: &style,
            history_briefs: history,
        },
    );
    let session_dir = data_dir
        .join("advisor_sessions")
        .join(format!("scheduled-{}", target_date.format("%Y%m%d")));
    let context_path = match core::advisor_context::write_session_context_atomic(&session_dir, &packet) {
        Ok(p) => p,
        Err(e) => return Some(format!("深度投顾降级（写入上下文失败：{e}），已保留客观底账")),
    };
    let system_instructions = core::advisor_session::build_system_instructions_at(
        &data_dir,
        &style.name,
        &style.body,
        core::advisor_runtime::AdvisorRunMode::DailyReport,
    );
    let engine_pref = cfg.engines.get(&cfg.default_engine_id);
    let selected_model = engine_pref.and_then(|p| p.selected_model.clone());
    let reasoning_effort = engine_pref.and_then(|p| p.reasoning_effort.clone());
    let session_title =
        core::advisor_session::format_advisor_session_title(chrono::Utc::now(), &style.name);
    let req = core::advisor_runtime::AdvisorRunRequest {
        run_id: format!("sched-{}", target_date.format("%Y%m%d")),
        session_id: None,
        engine_id: cfg.default_engine_id.clone(),
        mode: core::advisor_runtime::AdvisorRunMode::DailyReport,
        user_prompt: format!("请基于 {date_str} 收盘客观快照，按既定风格生成完整每日深度研报与盲区提示。"),
        system_instructions,
        context_path,
        session_dir,
        external_session_id: None,
        model_id: selected_model.clone(),
        reasoning_effort: reasoning_effort.clone(),
        session_title: Some(session_title),
        allow_web_search: cfg.allow_web_search,
        timeout_secs: 360,
    };
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    match core::advisor_runtime::run_advisor_turn(&data_dir, &cfg, req, cancel, |_| {}) {
        Ok(res) => {
            let meta = core::report::ReportMeta {
                engine_id: res.engine_id,
                style_id: style.id,
                style_name: style.name,
                model_id: res.resolved_model_id.or(selected_model),
                reasoning_effort,
                session_id: None,
                core_date: date_str.clone(),
                generated_at: chrono::Utc::now().to_rfc3339(),
                degraded: res.degraded,
                degraded_reason: res.degraded_reason,
                based_on_latest_trading_day: false,
            };
            let composed = core::report::compose_advisor_daily_report(&meta, &res.text, &facts_md);
            if let Err(e) = core::report::write_report_files_in(&data_dir.join("reports"), &date_str, &composed) {
                Some(format!("深度投顾写盘失败（{e}），已保留客观底账"))
            } else {
                None
            }
        }
        Err(e) => Some(format!("深度投顾降级（{e}），已保留客观底账")),
    }
}

/// 生成报告并把运行结果写到 reports/last_run.txt（成功）或 last_error.txt（失败）。
/// 用 catch_unwind 兜住 panic，保证 --report 无界面运行时也能落盘失败原因并退出 1。
/// 生成前先读交易日历：Closed 直接跳过（exit 0）；Unknown 仅工作日兜底并明确记录。
fn run_report_mode() {
    let decision = core::trading_calendar::today_report_decision();
    if let Some(message) = decision.gate.cli_message() {
        println!("{message}");
        return;
    }
    let mut note = decision.gate.note().map(str::to_string);
    let target_date = decision.date;
    if let Some(note) = &note {
        eprintln!("{note}");
    }
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        core::report::generate_daily_report(target_date)
    }));
    match outcome {
        Ok(Ok(path)) => {
            if let Some(adv_note) = maybe_enrich_scheduled_report(&path, target_date) {
                eprintln!("{adv_note}");
                note = Some(match note {
                    Some(prev) => format!("{prev}；{adv_note}"),
                    None => adv_note,
                });
            }
            let _ = record_report_success(&path, note.as_deref());
        }
        Ok(Err(e)) => {
            let _ = record_report_failure(&format!("{e:#}"));
            std::process::exit(1);
        }
        Err(payload) => {
            let msg = format!("报告生成 panic：{}", panic_payload_message(payload));
            let _ = record_report_failure(&msg);
            std::process::exit(1);
        }
    }
}

/// AI 连通性自检：不写 Key，只记录端点、模型与返回内容。
fn run_ai_test() {
    let dir = core::store::data_dir().join("reports");
    let _ = std::fs::create_dir_all(&dir);
    let cfg = core::ai_providers::active_or_default();
    let text = match crate::ai_request(
        "这是连接测试，请只回复四个字：连接成功",
        &cfg.base_url,
        &cfg.api_key,
        &cfg.model,
    ) {
        Ok(content) => format!(
            "OK\nbase_url: {}\nmodel: {}\napi_key_len: {}\n---\n{}",
            cfg.base_url,
            cfg.model,
            cfg.api_key.len(),
            content
        ),
        Err(e) => format!(
            "ERROR\nbase_url: {}\nmodel: {}\napi_key_len: {}\n---\n{}",
            cfg.base_url,
            cfg.model,
            cfg.api_key.len(),
            e
        ),
    };
    let _ = core::store::write_atomic(&dir.join("ai_test.txt"), text.as_bytes());
    if text.starts_with("ERROR") {
        std::process::exit(1);
    }
}

/// 额度自检：把聚合结果写成 JSON，便于无界面排查。
fn run_quota_test() {
    let dir = core::store::data_dir().join("reports");
    let _ = std::fs::create_dir_all(&dir);
    let cards = core::quota::fetch_quotas();
    let text = serde_json::to_string_pretty(&cards).unwrap_or_else(|_| "[]".to_string());
    let _ = core::store::write_atomic(&dir.join("quota_test.json"), text.as_bytes());
}

fn is_same_or_real_dir(dir: &std::path::Path, real: &std::path::Path) -> bool {
    core::store::is_same_or_inside_dir(dir, real)
}

fn resolve_isolated_data_dir(argv: &[String]) -> Result<std::path::PathBuf, String> {
    let raw = arg_value(argv, "--data-dir")
        .filter(|s| !s.trim().is_empty())
        .ok_or("必须显式指定 --data-dir <隔离目录>（不得默认写入真实 APPDATA）")?;
    let path = std::path::Path::new(&raw);
    let real = core::store::default_app_data_dir();
    let allow_real = has_mode_flag(argv, "--allow-real-data-dir");
    if is_same_or_real_dir(path, &real) && !allow_real {
        return Err("拒绝使用真实 %APPDATA%\\ashare-quant 目录或其子目录；请指定隔离 --data-dir，或显式传入 --allow-real-data-dir".to_string());
    }
    std::fs::create_dir_all(path).map_err(|e| format!("创建 --data-dir 失败：{e}"))?;
    let canon = std::fs::canonicalize(path).map_err(|e| format!("canonicalize --data-dir 失败：{e}"))?;
    if is_same_or_real_dir(&canon, &real) && !allow_real {
        return Err("拒绝使用真实 %APPDATA%\\ashare-quant 目录或其子目录；请指定隔离 --data-dir，或显式传入 --allow-real-data-dir".to_string());
    }
    Ok(canon)
}

fn run_compass_walkforward(argv: &[String]) -> Result<(), String> {
    let data_dir = resolve_isolated_data_dir(argv)?;
    if !core::store::set_data_dir_override(data_dir) {
        return Err("数据目录覆盖已被设置，不能重复指定".to_string());
    }
    let report = core::compass::analysis::real_data::run_real_walkforward()?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("序列化 compass 报告失败：{e}"))?;
    let path = core::store::data_dir().join("compass_walkforward_report.json");
    core::store::write_atomic(&path, json.as_bytes())
        .map_err(|e| format!("写入 {} 失败：{e:#}", path.display()))?;
    println!("COMPASS_WALKFORWARD_OK");
    println!("report: {}", path.display());
    for index in &report.indices {
        let wf = index
            .walk_forward
            .as_ref()
            .map(|w| {
                format!(
                    "{:?} oos={} priced={} states={} conclusion_allowed={}",
                    w.status,
                    w.oos_count,
                    w.priced_oos,
                    w.by_state.len(),
                    w.conclusion_allowed
                )
            })
            .unwrap_or_else(|| "none".to_string());
        println!(
            "{} {} points={} pe={} inputs={} wf={} gaps={}",
            index.index_code,
            index.index_name,
            index.points,
            index.pe_points,
            index.input_count,
            wf,
            index.gaps.len()
        );
    }
    for gap in &report.global_gaps {
        println!("GLOBAL_GAP {gap}");
    }
    Ok(())
}

/// 无界面模式判定结果（纯参数，不执行任何 I/O）。
#[derive(Debug, PartialEq, Eq)]
enum HeadlessInvocation {
    None,
    VersionInfoMissingPath,
    VersionInfo(String),
    CompassWalkforward,
    Serve,
    ServeWeb,
    SyncIncremental,
    SyncResearch,
    ImportConstituentsMissingPath,
    ImportConstituents(String),
    Report,
    AiTest,
    QuotaTest,
}

fn has_mode_flag(argv: &[String], flag: &str) -> bool {
    argv.iter().skip(1).any(|a| a == flag)
}

/// 保留拆分前 `main()` 的优先级与 `skip(1)` 语义：
/// --version-info → --compass-walkforward → --serve → --report → --ai-test → --quota-test。
fn classify_headless_args(argv: &[String]) -> HeadlessInvocation {
    // --version-info <file>：供更新助手在安装后回读四段运行版本（与 AppStatus 同源）。
    if let Some(pos) = argv.iter().position(|a| a == "--version-info") {
        return match argv.get(pos + 1) {
            Some(path) if !path.starts_with('-') => HeadlessInvocation::VersionInfo(path.clone()),
            _ => HeadlessInvocation::VersionInfoMissingPath,
        };
    }
    // --compass-walkforward：真实数据装配/样本外诊断；必须用 --data-dir 隔离。
    if has_mode_flag(argv, "--compass-walkforward") {
        return HeadlessInvocation::CompassWalkforward;
    }
    // --serve：本机 HTTP 服务（P1a），不初始化 WebView/托盘。
    // --serve-web：网页版启动入口，优先级在普通 --serve 之前。
    if has_mode_flag(argv, "--serve-web") {
        return HeadlessInvocation::ServeWeb;
    }
    if has_mode_flag(argv, "--serve") {
        return HeadlessInvocation::Serve;
    }
    // A-17 交易日历驱动增量 ETL（opt-in，支持 --dry-run / --date / --force；必须隔离 --data-dir 或显式 --allow-real-data-dir）。
    if has_mode_flag(argv, "--sync-incremental") {
        return HeadlessInvocation::SyncIncremental;
    }
    // 1.6.0 显式研究数据同步 / 手动成分 CSV 导入：不新增默认计划任务。
    if has_mode_flag(argv, "--sync-research") {
        return HeadlessInvocation::SyncResearch;
    }
    if let Some(pos) = argv.iter().position(|a| a == "--import-constituents") {
        return match argv.get(pos + 1) {
            Some(path) if !path.starts_with("--") => HeadlessInvocation::ImportConstituents(path.clone()),
            _ => HeadlessInvocation::ImportConstituentsMissingPath,
        };
    }
    // 无界面模式：供 Windows 计划任务收盘后生成每日研判报告
    if has_mode_flag(argv, "--report") {
        return HeadlessInvocation::Report;
    }
    // AI 连通性自检：读取本机 ai_config.json，结果写入 reports/ai_test.txt
    if has_mode_flag(argv, "--ai-test") {
        return HeadlessInvocation::AiTest;
    }
    // 额度自检：结果写入 reports/quota_test.json
    if has_mode_flag(argv, "--quota-test") {
        return HeadlessInvocation::QuotaTest;
    }
    HeadlessInvocation::None
}

fn arg_value(argv: &[String], flag: &str) -> Option<String> {
    for i in 1..argv.len() {
        if argv[i] == flag {
            return argv.get(i + 1).cloned().filter(|v| !v.starts_with("--"));
        }
        if let Some(rest) = argv[i].strip_prefix(&format!("{flag}=")) {
            return Some(rest.to_string());
        }
    }
    None
}

fn csv_arg(value: Option<String>) -> Vec<String> {
    value.map(|v| v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}

fn apply_data_dir_arg(argv: &[String]) -> Result<(), String> {
    let canonical = resolve_isolated_data_dir(argv)?;
    if !core::store::set_data_dir_override(canonical) {
        return Err("数据目录覆盖已被设置，不能重复指定".to_string());
    }
    Ok(())
}

fn parse_sync_research_options(argv: &[String]) -> core::hs300::SyncResearchOptions {
    let mut opt = core::hs300::SyncResearchOptions { as_of: arg_value(argv, "--as-of"), ..Default::default() };
    let sources = csv_arg(arg_value(argv, "--sources"));
    opt.sources = sources.into_iter().map(|s| s.to_lowercase()).collect();
    let funds = csv_arg(arg_value(argv, "--funds"));
    if !funds.is_empty() { opt.fund_codes = Some(funds); }
    opt.announcement_codes = csv_arg(arg_value(argv, "--announcement-codes"));
    if has_mode_flag(argv, "--include-announcements") && opt.announcement_codes.is_empty() {
        opt.announcement_codes = csv_arg(arg_value(argv, "--announcement-codes"));
    }
    if has_mode_flag(argv, "--include-announcements") && !opt.sources.iter().any(|s| s == "announcements" || s == "cninfo") {
        opt.sources.push("announcements".into());
    }
    opt.announcement_start = arg_value(argv, "--announcements-start");
    opt.announcement_end = arg_value(argv, "--announcements-end");
    opt
}

fn parse_sync_incremental_options(argv: &[String]) -> core::etl::IncrementalEtlOptions {
    core::etl::IncrementalEtlOptions {
        eval_date: arg_value(argv, "--date").or_else(|| arg_value(argv, "--as-of")),
        dry_run: has_mode_flag(argv, "--dry-run"),
        force: has_mode_flag(argv, "--force"),
        after_close: None,
    }
}

fn run_sync_incremental(argv: &[String]) -> Result<core::etl::IncrementalEtlReport, String> {
    apply_data_dir_arg(argv)?;
    let opts = parse_sync_incremental_options(argv);
    let data_dir = core::store::data_dir();
    let report = core::etl::run_incremental_etl_at(&data_dir, &opts)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("序列化增量 ETL 报告失败：{e}"))?;
    println!("{json}");
    Ok(report)
}

fn run_sync_research(argv: &[String]) -> Result<core::hs300::SyncResearchReport, String> {
    apply_data_dir_arg(argv)?;
    let mut db = core::db::ShisuiDb::open()?;
    let opts = parse_sync_research_options(argv);
    let report = core::hs300::sync_research_data(&mut db, &opts);
    let json = serde_json::to_string_pretty(&report).map_err(|e| format!("序列化研究同步报告失败：{e}"))?;
    let dir = core::store::data_dir().join("reports");
    let _ = std::fs::create_dir_all(&dir);
    let _ = core::store::write_atomic(&dir.join("research_sync_last.json"), json.as_bytes());
    println!("{json}");
    Ok(report)
}

fn run_import_constituents(argv: &[String], path: &str) -> Result<usize, String> {
    apply_data_dir_arg(argv)?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("读取成分 CSV 失败：{e}"))?;
    let mut db = core::db::ShisuiDb::open()?;
    let rows = core::hs300::import_constituents_csv(&mut db, &text)?;
    println!("{{\"ok\":true,\"rows\":{rows}}}");
    Ok(rows)
}

/// 处理无界面模式：`Some(code)` 表示已处理（调用方按 code 退出），`None` 表示继续桌面壳。
pub fn run_if_headless(argv: &[String]) -> Option<i32> {
    match classify_headless_args(argv) {
        HeadlessInvocation::None => None,
        HeadlessInvocation::VersionInfoMissingPath => {
            eprintln!("--version-info 缺少输出文件路径");
            Some(2)
        }
        HeadlessInvocation::VersionInfo(path) => {
            if let Err(e) = core::update::write_version_info(std::path::Path::new(&path)) {
                eprintln!("--version-info 失败：{e}");
                Some(1)
            } else {
                Some(0)
            }
        }
        HeadlessInvocation::CompassWalkforward => {
            if let Err(e) = run_compass_walkforward(argv) {
                eprintln!("--compass-walkforward 失败：{e}");
                Some(1)
            } else {
                Some(0)
            }
        }
        HeadlessInvocation::Serve => {
            if let Err(e) = serve::run_from_args(argv) {
                eprintln!("--serve 启动失败：{e}");
                Some(1)
            } else {
                Some(0)
            }
        }
        HeadlessInvocation::ServeWeb => match serve::run_web_from_args(argv) {
            Ok(()) => Some(0),
            Err(e) => {
                serve::report_web_error(&e);
                Some(1)
            }
        },
        HeadlessInvocation::SyncIncremental => match run_sync_incremental(argv) {
            Ok(rep) => {
                if rep.ok {
                    Some(0)
                } else {
                    Some(1)
                }
            }
            Err(e) => {
                eprintln!("--sync-incremental 失败：{e}");
                Some(1)
            }
        },
        HeadlessInvocation::SyncResearch => {
            match run_sync_research(argv) {
                Ok(rep) => {
                    if rep.ok { Some(0) } else { Some(1) }
                }
                Err(e) => { eprintln!("--sync-research 失败：{e}"); Some(1) }
            }
        }
        HeadlessInvocation::ImportConstituentsMissingPath => {
            eprintln!("--import-constituents 缺少 CSV 文件路径");
            Some(2)
        }
        HeadlessInvocation::ImportConstituents(path) => {
            match run_import_constituents(argv, &path) {
                Ok(_) => Some(0),
                Err(e) => { eprintln!("--import-constituents 失败：{e}"); Some(1) }
            }
        }
        HeadlessInvocation::Report => {
            run_report_mode();
            Some(0)
        }
        HeadlessInvocation::AiTest => {
            run_ai_test();
            Some(0)
        }
        HeadlessInvocation::QuotaTest => {
            run_quota_test();
            Some(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_args_returns_none() {
        assert_eq!(classify_headless_args(&[]), HeadlessInvocation::None);
        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe"])),
            HeadlessInvocation::None
        );
    }

    #[test]
    fn version_info_missing_path_returns_exit_2() {
        let argv = args(&["Shisui.exe", "--version-info"]);
        assert_eq!(
            classify_headless_args(&argv),
            HeadlessInvocation::VersionInfoMissingPath
        );
        assert_eq!(run_if_headless(&argv), Some(2));
    }

    #[test]
    fn version_info_takes_priority_over_other_modes() {
        assert_eq!(
            classify_headless_args(&args(&[
                "Shisui.exe",
                "--serve",
                "--report",
                "--version-info",
                "C:\\tmp\\version.txt",
            ])),
            HeadlessInvocation::VersionInfo("C:\\tmp\\version.txt".to_string())
        );
    }

    #[test]
    fn compass_walkforward_priority() {
        assert_eq!(
            classify_headless_args(&args(&[
                "Shisui.exe",
                "--serve",
                "--report",
                "--compass-walkforward",
            ])),
            HeadlessInvocation::CompassWalkforward
        );
    }

    #[test]
    fn serve_priority_over_report_ai_quota() {
        assert_eq!(
            classify_headless_args(&args(&[
                "Shisui.exe",
                "--report",
                "--ai-test",
                "--quota-test",
                "--serve",
            ])),
            HeadlessInvocation::Serve
        );
    }

    #[test]
    fn serve_web_is_classified_before_serve() {
        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe", "--serve-web"])),
            HeadlessInvocation::ServeWeb
        );
        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe", "--serve", "--serve-web"])),
            HeadlessInvocation::ServeWeb
        );
        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe", "--serve"])),
            HeadlessInvocation::Serve
        );
    }

    #[test]
    fn report_priority_over_ai_and_quota() {
        assert_eq!(
            classify_headless_args(&args(&[
                "Shisui.exe",
                "--quota-test",
                "--ai-test",
                "--report",
            ])),
            HeadlessInvocation::Report
        );
    }

    #[test]
    fn ai_test_priority_over_quota() {
        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe", "--quota-test", "--ai-test"])),
            HeadlessInvocation::AiTest
        );
    }

    #[test]
    fn quota_only() {
        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe", "--quota-test"])),
            HeadlessInvocation::QuotaTest
        );
    }

    #[test]
    fn program_name_is_skipped_for_mode_flags() {
        assert_eq!(
            classify_headless_args(&args(&["--report"])),
            HeadlessInvocation::None
        );
        assert_eq!(
            classify_headless_args(&args(&["--serve"])),
            HeadlessInvocation::None
        );
        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe", "--report"])),
            HeadlessInvocation::Report
        );
        // --version-info 沿用旧 main 的全 argv position 语义（仅程序名等于该串的极端场景）。
        assert_eq!(
            classify_headless_args(&args(&["--version-info"])),
            HeadlessInvocation::VersionInfoMissingPath
        );
        // 后续参数以 '-' 开头时不得误当作输出文件路径。
        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe", "--version-info", "--serve"])),
            HeadlessInvocation::VersionInfoMissingPath
        );
    }

    #[test]
    fn sync_research_and_import_modes_classify_before_report() {
        assert_eq!(classify_headless_args(&args(&["Shisui.exe", "--sync-research", "--as-of", "2026-12-16"])), HeadlessInvocation::SyncResearch);
        assert_eq!(classify_headless_args(&args(&["Shisui.exe", "--report", "--sync-research"])), HeadlessInvocation::SyncResearch);
        assert_eq!(classify_headless_args(&args(&["Shisui.exe", "--import-constituents", "C:\\tmp\\adj.csv"])), HeadlessInvocation::ImportConstituents("C:\\tmp\\adj.csv".into()));
        assert_eq!(classify_headless_args(&args(&["Shisui.exe", "--import-constituents"])), HeadlessInvocation::ImportConstituentsMissingPath);
        let opts = parse_sync_research_options(&args(&["Shisui.exe", "--sync-research", "--as-of=2026-12-16", "--sources", "csindex,sse", "--funds", "510300,510310", "--include-announcements", "--announcement-codes", "000001"]));
        assert_eq!(opts.as_of.as_deref(), Some("2026-12-16"));
        assert_eq!(opts.sources, vec!["csindex", "sse", "announcements"]);
        assert_eq!(opts.fund_codes.unwrap(), vec!["510300", "510310"]);
        assert_eq!(opts.announcement_codes, vec!["000001"]);
        let defaults = parse_sync_research_options(&args(&["Shisui.exe", "--sync-research"]));
        assert!(defaults.sources.is_empty(), "CLI 空 sources 交给同步服务默认 csindex+sse+breadth，公告不默认");
        assert!(defaults.announcement_codes.is_empty());

        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe", "--sync-incremental", "--dry-run"])),
            HeadlessInvocation::SyncIncremental
        );
        let inc = parse_sync_incremental_options(&args(&[
            "Shisui.exe",
            "--sync-incremental",
            "--date",
            "2026-12-21",
            "--dry-run",
            "--force",
        ]));
        assert_eq!(inc.eval_date.as_deref(), Some("2026-12-21"));
        assert!(inc.dry_run);
        assert!(inc.force);
    }

    #[test]
    fn unknown_flags_only_returns_none() {
        assert_eq!(
            classify_headless_args(&args(&["Shisui.exe", "--unknown", "--port", "1234"])),
            HeadlessInvocation::None
        );
    }

    #[test]
    fn isolated_data_dir_rejects_trailing_slash_dot_and_subdirectory_of_real_appdata() {
        let real = std::path::PathBuf::from(r"C:\nonexistent-shisui-appdata-test\ashare-quant");
        let trailing = std::path::PathBuf::from(r"C:\nonexistent-shisui-appdata-test\ashare-quant\");
        let fwd = std::path::PathBuf::from("C:/nonexistent-shisui-appdata-test/ashare-quant");
        let dotdot = std::path::PathBuf::from(r"C:\nonexistent-shisui-appdata-test\x\..\ashare-quant");
        let sub = real.join("cache");
        assert!(is_same_or_real_dir(&trailing, &real));
        assert!(is_same_or_real_dir(&fwd, &real));
        assert!(is_same_or_real_dir(&dotdot, &real));
        assert!(is_same_or_real_dir(&sub, &real));
        assert!(!is_same_or_real_dir(
            std::path::Path::new(r"C:\nonexistent-shisui-appdata-test\isolated"),
            &real
        ));
    }
}
