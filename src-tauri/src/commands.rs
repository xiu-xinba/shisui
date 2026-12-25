//! `--serve` 与 Tauri 共用的命令分发层（P1a）。
//!
//! 所有业务实现仍在 main.rs 的既有 `#[tauri::command]` 函数里；本模块只做
//! `cmd + args(JSON) -> Value` 的解析、调用与序列化，避免两份业务逻辑。
//! Tauri 的命令名由本模块同名包装函数提供（`commands::foo`）。

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

fn pick<'a>(args: &'a Value, names: &[&str]) -> Option<&'a Value> {
    names
        .iter()
        .find_map(|n| args.get(*n).filter(|v| !v.is_null()))
}

fn req<T: DeserializeOwned>(args: &Value, names: &[&str], label: &str) -> Result<T, String> {
    let raw = args
        .get(names[0])
        .or_else(|| names.iter().skip(1).find_map(|n| args.get(*n)))
        .cloned()
        .unwrap_or(Value::Null);
    if raw.is_null() {
        return Err(format!("参数缺失：{label}"));
    }
    serde_json::from_value(raw).map_err(|e| format!("参数 {label} 无效：{e}"))
}

fn opt<T: DeserializeOwned>(args: &Value, names: &[&str], label: &str) -> Result<Option<T>, String> {
    match pick(args, names) {
        None => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|e| format!("参数 {label} 无效：{e}")),
    }
}

fn out<T: Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| format!("响应序列化失败：{e}"))
}

fn unsupported(cmd: &str) -> Result<Value, String> {
    Err(format!("--serve 模式暂不支持：{cmd}"))
}

fn expected_revision_arg(args: &Value) -> Result<String, String> {
    req(
        args,
        &["expected_revision", "expectedRevision"],
        "expected_revision",
    )
}

/// 唯一分发入口：serve 直接调用；Tauri 的包装函数也调用它。
pub async fn dispatch(cmd: &str, args: Value) -> Result<Value, String> {
    let args = if args.is_null() {
        Value::Object(serde_json::Map::new())
    } else {
        args
    };
    if !args.is_object() {
        return Err("args 必须是对象".to_string());
    }
    match cmd {
        "fetch_market" => {
            let force: Option<bool> = opt(&args, &["force"], "force")?;
            out(crate::fetch_market(force).await?)
        }
        "load_holdings" => out(crate::load_holdings()?),
        "save_holdings" => {
            let holdings: Vec<crate::core::store::Holding> =
                req(&args, &["holdings"], "holdings")?;
            out(crate::save_holdings(holdings)?)
        }
        "load_holdings_state" => out(crate::load_holdings_state()?),
        "save_holdings_checked" => {
            let holdings: Vec<crate::core::store::Holding> =
                req(&args, &["holdings"], "holdings")?;
            let expected_revision = expected_revision_arg(&args)?;
            out(crate::save_holdings_checked(holdings, expected_revision)?)
        }
        "get_quote_snapshot" => {
            let holdings: Vec<crate::core::store::Holding> =
                req(&args, &["holdings"], "holdings")?;
            out(crate::get_quote_snapshot(holdings).await?)
        }
        "compute_signals" => {
            let holdings: Vec<crate::core::store::Holding> =
                req(&args, &["holdings"], "holdings")?;
            let quotes: Option<Vec<crate::core::data::QuotePoint>> =
                opt(&args, &["quotes"], "quotes")?;
            out(crate::compute_signals(holdings, quotes).await?)
        }
        "get_portfolio_review" => {
            let holdings: Vec<crate::core::store::Holding> =
                req(&args, &["holdings"], "holdings")?;
            let quotes: Option<Vec<crate::core::data::QuotePoint>> =
                opt(&args, &["quotes"], "quotes")?;
            out(crate::get_portfolio_review(holdings, quotes).await?)
        }
        "get_etf_metrics" => {
            let fund_code: String = req(&args, &["fundCode", "fund_code"], "fundCode")?;
            out(crate::get_etf_metrics(fund_code).await?)
        }
        "get_close_pref" => out(crate::get_close_pref()),
        "save_close_pref" => {
            let action: String = req(&args, &["action"], "action")?;
            out(crate::save_close_pref(action)?)
        }
        "get_start_hidden" => out(crate::get_start_hidden()),
        "set_start_hidden" => {
            let value: bool = req(&args, &["value"], "value")?;
            out(crate::set_start_hidden(value)?)
        }
        "get_discipline" => out(crate::get_discipline()),
        "save_discipline" => {
            let field: String = req(&args, &["field"], "field")?;
            let value: bool = req(&args, &["value"], "value")?;
            out(crate::save_discipline(field, value).await?)
        }
        "clear_data_cache" => {
            crate::clear_data_cache();
            Ok(Value::Null)
        }
        "list_ai_providers" => out(crate::list_ai_providers().await?),
        "save_ai_provider" => {
            let provider: crate::core::ai_providers::ProviderInput =
                req(&args, &["provider"], "provider")?;
            out(crate::save_ai_provider(provider).await?)
        }
        "delete_ai_provider" => {
            let id: String = req(&args, &["id"], "id")?;
            out(crate::delete_ai_provider(id).await?)
        }
        "set_active_ai_provider" => {
            let id: String = req(&args, &["id"], "id")?;
            out(crate::set_active_ai_provider(id).await?)
        }
        "fetch_ai_models" => {
            let base_url: String = req(&args, &["baseUrl", "base_url"], "baseUrl")?;
            let api_key: String = req(&args, &["apiKey", "api_key"], "apiKey")?;
            let provider_id: Option<String> =
                opt(&args, &["providerId", "provider_id"], "providerId")?;
            out(crate::fetch_ai_models(base_url, api_key, provider_id).await?)
        }
        "ai_chat" => {
            let prompt: String = req(&args, &["prompt"], "prompt")?;
            let base_url: String = req(&args, &["base_url", "baseUrl"], "base_url")?;
            let api_key: String = req(&args, &["api_key", "apiKey"], "api_key")?;
            let model: String = req(&args, &["model"], "model")?;
            let provider_id: Option<String> =
                opt(&args, &["provider_id", "providerId"], "provider_id")?;
            out(crate::ai_chat(prompt, base_url, api_key, model, provider_id).await?)
        }
        "fetch_quotas" => out(crate::fetch_quotas().await),
        "get_app_status" => out(crate::get_app_status().await?),
        "get_pack_status" => out(crate::core::pack_cmd::get_pack_status()?),
        "get_data_health" => out(crate::core::pack_cmd::get_data_health().await?),
        "get_hs300_research" => {
            let as_of: Option<String> = opt(&args, &["as_of", "asOf"], "as_of")?;
            let cutoff: Option<String> = opt(&args, &["knowledge_cutoff", "knowledgeCutoff"], "knowledge_cutoff")?;
            out(crate::core::hs300::get_hs300_research(as_of, cutoff)?)
        }
        "get_sse50_research" => {
            let as_of: Option<String> = opt(&args, &["as_of", "asOf"], "as_of")?;
            let cutoff: Option<String> = opt(&args, &["knowledge_cutoff", "knowledgeCutoff"], "knowledge_cutoff")?;
            let code: Option<String> = opt(&args, &["code"], "code")?;
            out(crate::core::sse50::get_sse50_research(as_of, cutoff, code)?)
        }
        "get_overseas_research" => {
            let result = tokio::task::spawn_blocking(crate::core::overseas::get_overseas_research)
                .await
                .map_err(|e| format!("OVERSEAS_RESEARCH_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "sync_research_data" => {
            let scope: Option<String> = opt(&args, &["scope"], "scope")?;
            let report = tokio::task::spawn_blocking(move || crate::core::hs300::sync_research_data_for_ui(scope)).await.map_err(|e| format!("RESEARCH_SYNC_THREAD_FAILED: {e}"))??;
            out(report)
        }
        "get_compass_readiness" => out(crate::core::compass::readiness()),
        "get_compass_assessment" => {
            let index_code: String = req(&args, &["index_code", "indexCode"], "index_code")?;
            let result = tokio::task::spawn_blocking(move || {
                crate::core::compass::analysis::real_data::assess_current(&index_code)
            })
            .await
            .map_err(|e| format!("FEATURE_ASSESSMENT_FAILED：{e}"))?;
            out(result?)
        }
        "get_compass_walkforward_report" => out(
            crate::core::compass::analysis::real_data::walkforward_report_summary(),
        ),
        "update_pack" => out(crate::core::pack_cmd::update_pack().await?),
        "rollback_pack" => out(crate::core::pack_cmd::rollback_pack()?),
        "import_pack_to_db" => {
            let pack_dir: Option<String> = opt(&args, &["pack_dir", "packDir"], "pack_dir")?;
            let result = tokio::task::spawn_blocking(move || {
                crate::core::pack_cmd::import_pack_to_db(pack_dir)
            })
            .await
            .map_err(|e| format!("PACK_IMPORT_THREAD_FAILED：{e}"))?;
            out(result?)
        }
        "fetch_stock_financials" => {
            let code: String = req(&args, &["code"], "code")?;
            let years: Option<u8> = opt(&args, &["years"], "years")?;
            crate::core::research_cmd::fetch_stock_financials(code, years).await
        }
        "get_data_source_tokens" => out(crate::core::app_prefs::data_tokens_view()),
        "set_data_source_token" => {
            let provider: String = req(&args, &["provider"], "provider")?;
            let token: String = req(&args, &["token"], "token")?;
            out(crate::core::app_prefs::set_data_token(&provider, &token)?)
        }
        "check_update" => out(crate::check_update().await?),
        "run_report_now" => out(crate::run_report_now().await?),
        "list_daily_reports" => {
            let result = tokio::task::spawn_blocking(crate::core::report::list_daily_reports)
                .await
                .map_err(|e| format!("DAILY_REPORT_LIST_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "read_daily_report" => {
            let id: Option<String> = opt(&args, &["id"], "id")?;
            let result = tokio::task::spawn_blocking(move || crate::core::report::read_daily_report(id))
                .await
                .map_err(|e| format!("DAILY_REPORT_READ_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "get_advisor_config" => {
            let result = tokio::task::spawn_blocking(|| {
                crate::core::advisor_profile::load_advisor_config_at(&crate::core::store::data_dir())
            })
            .await
            .map_err(|e| format!("ADVISOR_CONFIG_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "save_advisor_config" => {
            let config: crate::core::advisor_profile::AdvisorConfig =
                req(&args, &["config"], "config")?;
            let result = tokio::task::spawn_blocking(move || {
                let dir = crate::core::store::data_dir();
                let existing = crate::core::advisor_profile::load_advisor_config_at(&dir)?;
                crate::validate_advisor_custom_paths(&existing, &config)?;
                crate::core::advisor_profile::save_advisor_config_at(&dir, &config)
            })
            .await
            .map_err(|e| format!("ADVISOR_CONFIG_SAVE_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "list_advisor_styles" => {
            let result = tokio::task::spawn_blocking(|| {
                crate::core::advisor_profile::list_styles_at(&crate::core::store::data_dir())
            })
            .await
            .map_err(|e| format!("ADVISOR_STYLES_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "save_advisor_style" => {
            let id: String = req(&args, &["id"], "id")?;
            let name: String = req(&args, &["name"], "name")?;
            let description: String =
                opt(&args, &["description"], "description")?.unwrap_or_default();
            let body: String = req(&args, &["body"], "body")?;
            let result = tokio::task::spawn_blocking(move || {
                crate::core::advisor_profile::save_custom_style_at(
                    &crate::core::store::data_dir(),
                    &id,
                    &name,
                    &description,
                    &body,
                )
            })
            .await
            .map_err(|e| format!("ADVISOR_STYLE_SAVE_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "delete_advisor_style" => {
            let id: String = req(&args, &["id"], "id")?;
            let result = tokio::task::spawn_blocking(move || {
                crate::core::advisor_profile::delete_custom_style_at(
                    &crate::core::store::data_dir(),
                    &id,
                )
            })
            .await
            .map_err(|e| format!("ADVISOR_STYLE_DELETE_THREAD_FAILED: {e}"))?;
            result?;
            Ok(Value::Null)
        }
        "list_advisor_engines" => {
            let result = tokio::task::spawn_blocking(|| {
                let dir = crate::core::store::data_dir();
                let cfg = crate::core::advisor_profile::load_advisor_config_at(&dir)?;
                Ok::<_, String>(crate::core::advisor_runtime::probe_all_engines(&dir, &cfg))
            })
            .await
            .map_err(|e| format!("ADVISOR_ENGINES_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "check_advisor_engine_update" => {
            let engine_id: String = req(&args, &["engine_id", "engineId"], "engine_id")?;
            let result = tokio::task::spawn_blocking(move || {
                let dir = crate::core::store::data_dir();
                let cfg = crate::core::advisor_profile::load_advisor_config_at(&dir)?;
                let current_ver = crate::core::advisor_runtime::probe_all_engines(&dir, &cfg)
                    .into_iter()
                    .find(|e| e.id == engine_id)
                    .and_then(|e| e.version);
                crate::core::advisor_runtime::check_engine_release(
                    &engine_id,
                    current_ver.as_deref(),
                )
            })
            .await
            .map_err(|e| format!("ADVISOR_UPDATE_CHECK_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "stop_advisor_engine" => {
            let engine_id: String = req(&args, &["engine_id", "engineId"], "engine_id")?;
            tokio::task::spawn_blocking(move || {
                crate::core::advisor_runtime::stop_managed_server(&engine_id);
            })
            .await
            .map_err(|e| format!("ADVISOR_STOP_THREAD_FAILED: {e}"))?;
            Ok(Value::Null)
        }
        "restart_advisor_engine" => {
            let engine_id: String = req(&args, &["engine_id", "engineId"], "engine_id")?;
            let result = tokio::task::spawn_blocking(move || {
                let dir = crate::core::store::data_dir();
                let cfg = crate::core::advisor_profile::load_advisor_config_at(&dir)?;
                crate::core::advisor_runtime::restart_managed_server(&dir, &cfg, &engine_id)
            })
            .await
            .map_err(|e| format!("ADVISOR_RESTART_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "generate_advisor_daily_report" => {
            let date_id: Option<String> = opt(&args, &["date_id", "dateId"], "date_id")?;
            let engine_id: Option<String> = opt(&args, &["engine_id", "engineId"], "engine_id")?;
            let style_id: Option<String> = opt(&args, &["style_id", "styleId"], "style_id")?;
            let run_id: Option<String> = opt(&args, &["run_id", "runId"], "run_id")?;
            let result = tokio::task::spawn_blocking(move || {
                crate::core::advisor_session::generate_advisor_daily_report_blocking(
                    &crate::core::store::data_dir(),
                    date_id.as_deref(),
                    engine_id.as_deref(),
                    style_id.as_deref(),
                    run_id.as_deref(),
                )
            })
            .await
            .map_err(|e| format!("ADVISOR_REPORT_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "list_advisor_sessions" => {
            let report_date: Option<String> =
                opt(&args, &["report_date", "reportDate"], "report_date")?;
            let result = tokio::task::spawn_blocking(move || {
                crate::core::advisor_profile::list_sessions_at(
                    &crate::core::store::data_dir(),
                    report_date.as_deref(),
                )
            })
            .await
            .map_err(|e| format!("ADVISOR_SESSIONS_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "get_advisor_session_messages" => {
            let session_id: String = req(&args, &["session_id", "sessionId"], "session_id")?;
            let result = tokio::task::spawn_blocking(move || {
                crate::core::advisor_profile::list_messages_at(
                    &crate::core::store::data_dir(),
                    &session_id,
                )
            })
            .await
            .map_err(|e| format!("ADVISOR_MESSAGES_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "send_advisor_message" => {
            let session_id: Option<String> =
                opt(&args, &["session_id", "sessionId"], "session_id")?;
            let report_date: Option<String> =
                opt(&args, &["report_date", "reportDate"], "report_date")?;
            let engine_id: Option<String> = opt(&args, &["engine_id", "engineId"], "engine_id")?;
            let style_id: Option<String> = opt(&args, &["style_id", "styleId"], "style_id")?;
            let content: String = req(&args, &["content"], "content")?;
            let run_id: Option<String> = opt(&args, &["run_id", "runId"], "run_id")?;
            let result = tokio::task::spawn_blocking(move || {
                crate::core::advisor_session::send_advisor_message_blocking(
                    &crate::core::store::data_dir(),
                    session_id.as_deref(),
                    report_date.as_deref(),
                    engine_id.as_deref(),
                    style_id.as_deref(),
                    &content,
                    run_id.as_deref(),
                )
            })
            .await
            .map_err(|e| format!("ADVISOR_CHAT_THREAD_FAILED: {e}"))?;
            out(result?)
        }
        "cancel_advisor_run" => {
            let run_id: String = req(&args, &["run_id", "runId"], "run_id")?;
            out(crate::core::advisor_session::cancel_advisor_run(&run_id))
        }
        "delete_advisor_session" => {
            let session_id: String = req(&args, &["session_id", "sessionId"], "session_id")?;
            let result = tokio::task::spawn_blocking(move || {
                crate::core::advisor_profile::delete_session_at(
                    &crate::core::store::data_dir(),
                    &session_id,
                )
            })
            .await
            .map_err(|e| format!("ADVISOR_SESSION_DELETE_THREAD_FAILED: {e}"))?;
            result?;
            Ok(Value::Null)
        }
        "set_daily_task" => {
            let enabled: bool = req(&args, &["enabled"], "enabled")?;
            out(crate::set_daily_task(enabled).await?)
        }
        "open_folder" => {
            let kind: String = req(&args, &["kind"], "kind")?;
            out(crate::open_folder(kind)?)
        }
        "reveal_report" => {
            let path: String = req(&args, &["path"], "path")?;
            out(crate::reveal_report(path)?)
        }
        // 窗口相关：桌面端由 Tauri 原生命令处理；serve 返回空操作。
        "set_window_theme" | "is_fullscreen" | "toggle_fullscreen" | "exit_fullscreen" => {
            Ok(Value::Null)
        }
        "dev_ocr_test" => Ok(Value::Null),
        "pick_holdings_file" | "parse_holdings_file" | "pick_image" | "run_ocr"
        | "read_ocr_preview" | "build_research_snapshot" | "generate_research_report"
        | "save_research_bundle" | "export_research_bundle" | "export_evidence_pack"
        | "import_research_bundle" | "parse_financial_text" | "save_financial_report"
        | "prepare_update" | "install_update" | "exit_app" | "hide_to_tray"
        | "preview_sse50_financials_csv" | "import_sse50_financials_csv"
        | "export_daily_report" | "install_advisor_engine"
        | "import_advisor_engine_local" | "uninstall_advisor_engine"
        | "pick_advisor_engine_file" => {
            unsupported(cmd)
        }
        other => Err(format!("未知命令：{other}")),
    }
}

macro_rules! wrapper {
    ($name:ident $(, $arg:ident : $ty:ty)* $(,)?) => {
        #[tauri::command]
        pub async fn $name($($arg: $ty),*) -> Result<serde_json::Value, String> {
            #[allow(unused_mut)]
            let mut args = serde_json::Map::new();
            $(
                args.insert(
                    stringify!($arg).to_string(),
                    serde_json::to_value($arg).map_err(|e| format!("参数序列化失败：{e}"))?,
                );
            )*
            dispatch(stringify!($name), Value::Object(args)).await
        }
    };
}

/// 前端与 `--serve` 统一按 snake_case 传参的 Tauri 包装宏，避免 Tauri 2 默认 camelCase 导致缺失键报错。
macro_rules! wrapper_snake {
    ($name:ident $(, $arg:ident : $ty:ty)* $(,)?) => {
        #[tauri::command(rename_all = "snake_case")]
        pub async fn $name($($arg: $ty),*) -> Result<serde_json::Value, String> {
            #[allow(unused_mut)]
            let mut args = serde_json::Map::new();
            $(
                args.insert(
                    stringify!($arg).to_string(),
                    serde_json::to_value($arg).map_err(|e| format!("参数序列化失败：{e}"))?,
                );
            )*
            dispatch(stringify!($name), Value::Object(args)).await
        }
    };
}

wrapper!(fetch_market, force: Option<bool>);
wrapper!(load_holdings);
wrapper!(save_holdings, holdings: Vec<crate::core::store::Holding>);
wrapper!(load_holdings_state);
wrapper!(get_quote_snapshot, holdings: Vec<crate::core::store::Holding>);
wrapper!(
    compute_signals,
    holdings: Vec<crate::core::store::Holding>,
    quotes: Option<Vec<crate::core::data::QuotePoint>>
);
wrapper!(
    get_portfolio_review,
    holdings: Vec<crate::core::store::Holding>,
    quotes: Option<Vec<crate::core::data::QuotePoint>>
);
wrapper!(get_etf_metrics, fund_code: String);
wrapper!(get_close_pref);
wrapper!(save_close_pref, action: String);
wrapper!(get_start_hidden);
wrapper!(set_start_hidden, value: bool);
wrapper!(get_discipline);
wrapper!(save_discipline, field: String, value: bool);
wrapper!(clear_data_cache);
wrapper!(list_ai_providers);
wrapper!(
    save_ai_provider,
    provider: crate::core::ai_providers::ProviderInput
);
wrapper!(delete_ai_provider, id: String);
wrapper!(set_active_ai_provider, id: String);
wrapper!(fetch_quotas);
wrapper!(get_app_status);
wrapper!(get_pack_status);
wrapper!(get_data_health);
wrapper!(get_hs300_research, as_of: Option<String>, knowledge_cutoff: Option<String>);
wrapper!(get_sse50_research, as_of: Option<String>, knowledge_cutoff: Option<String>, code: Option<String>);
wrapper!(get_overseas_research);
wrapper!(sync_research_data, scope: Option<String>);
wrapper!(get_compass_readiness);
wrapper!(get_compass_assessment, index_code: String);
wrapper!(get_compass_walkforward_report);
wrapper!(update_pack);
wrapper!(rollback_pack);
wrapper!(import_pack_to_db, pack_dir: Option<String>);
wrapper!(fetch_stock_financials, code: String, years: Option<u8>);
wrapper!(get_data_source_tokens);
wrapper!(set_data_source_token, provider: String, token: String);
wrapper!(check_update);
wrapper!(run_report_now);
wrapper!(list_daily_reports);
wrapper!(read_daily_report, id: Option<String>);
wrapper!(get_advisor_config);
wrapper!(save_advisor_config, config: crate::core::advisor_profile::AdvisorConfig);
wrapper!(list_advisor_styles);
wrapper!(save_advisor_style, id: String, name: String, description: Option<String>, body: String);
wrapper!(delete_advisor_style, id: String);
wrapper!(list_advisor_engines);
wrapper_snake!(check_advisor_engine_update, engine_id: String);
wrapper_snake!(stop_advisor_engine, engine_id: String);
wrapper_snake!(restart_advisor_engine, engine_id: String);
wrapper_snake!(
    generate_advisor_daily_report,
    date_id: Option<String>,
    engine_id: Option<String>,
    style_id: Option<String>,
    run_id: Option<String>
);
wrapper_snake!(list_advisor_sessions, report_date: Option<String>);
wrapper_snake!(get_advisor_session_messages, session_id: String);
wrapper_snake!(
    send_advisor_message,
    session_id: Option<String>,
    report_date: Option<String>,
    engine_id: Option<String>,
    style_id: Option<String>,
    content: String,
    run_id: Option<String>
);
wrapper_snake!(cancel_advisor_run, run_id: String);
wrapper_snake!(delete_advisor_session, session_id: String);
wrapper!(set_daily_task, enabled: bool);
wrapper!(open_folder, kind: String);
wrapper!(reveal_report, path: String);

/// checked save 的契约参数使用 snake_case；serve dispatch 同时接受 expectedRevision。
#[tauri::command(rename_all = "snake_case")]
pub async fn save_holdings_checked(
    holdings: Vec<crate::core::store::Holding>,
    expected_revision: String,
) -> Result<serde_json::Value, String> {
    dispatch(
        "save_holdings_checked",
        json!({
            "holdings": holdings,
            "expected_revision": expected_revision,
        }),
    )
    .await
}

#[tauri::command(rename_all = "camelCase")]
pub async fn fetch_ai_models(
    base_url: String,
    api_key: String,
    provider_id: Option<String>,
) -> Result<serde_json::Value, String> {
    dispatch(
        "fetch_ai_models",
        json!({ "base_url": base_url, "api_key": api_key, "provider_id": provider_id }),
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn ai_chat(
    prompt: String,
    base_url: String,
    api_key: String,
    model: String,
    provider_id: Option<String>,
) -> Result<serde_json::Value, String> {
    dispatch(
        "ai_chat",
        json!({
            "prompt": prompt,
            "base_url": base_url,
            "api_key": api_key,
            "model": model,
            "provider_id": provider_id,
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_save_requires_expected_revision() {
        let err = expected_revision_arg(&json!({ "holdings": [] })).unwrap_err();
        assert!(err.contains("expected_revision"), "{err}");
    }

    #[test]
    fn checked_save_accepts_snake_and_camel_case_revision() {
        assert_eq!(
            expected_revision_arg(&json!({ "expected_revision": "sha256:absent" })).unwrap(),
            "sha256:absent"
        );
        assert_eq!(
            expected_revision_arg(&json!({ "expectedRevision": "sha256:absent" })).unwrap(),
            "sha256:absent"
        );
    }

    #[test]
    fn compass_readiness_and_unknown_assessment_dispatch() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async {
            let value = dispatch("get_compass_readiness", json!({}))
                .await
                .expect("readiness dispatch");
            assert_eq!(
                value["indices"].as_array().map(Vec::len),
                Some(6),
                "{value}"
            );
            assert!(
                value["gaps"].as_array().is_some_and(|g| !g.is_empty()),
                "{value}"
            );
            assert_eq!(
                value["indices"][0]["selection"]["representative"]["fund_code"].as_str(),
                Some("510300")
            );
            assert_eq!(
                value["indices"][0]["rows"][0]["license_status"].as_str(),
                Some("unverified")
            );

            let err = dispatch(
                "get_compass_assessment",
                json!({ "index_code": "999999" }),
            )
            .await
            .expect_err("unknown index must fail");
            assert!(err.starts_with("FEATURE_UNKNOWN_INDEX"), "{err}");

            // Tauri 直连用 camelCase（indexCode）；--serve dispatch 必须同样接受，
            // 否则网页端在 serve 下会失败或两侧契约漂移。
            let err_camel = dispatch(
                "get_compass_assessment",
                json!({ "indexCode": "999999" }),
            )
            .await
            .expect_err("unknown index must fail with camelCase args too");
            assert!(err_camel.starts_with("FEATURE_UNKNOWN_INDEX"), "{err_camel}");
        });
    }
}
