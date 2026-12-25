#[allow(dead_code)]
pub mod advisor_context;
#[allow(dead_code)]
pub mod advisor_profile;
#[allow(dead_code)]
pub mod advisor_runtime;
pub mod ai_endpoint;
pub mod ai_models;
pub mod ai_providers;
pub mod app_prefs;
// 1.4.0a：只读就绪矩阵/口径模块，尚未接 UI 或命令；1.4.0b 接线后移除 allow。
#[allow(dead_code)]
pub mod compass;
pub mod data;
pub mod db;
pub mod etf_metrics;
pub mod etf_registry;
pub mod etl;
pub mod financial_fetch;
pub mod holdings_import;
pub mod hs300;
pub mod ocr;
pub mod overseas;
pub mod pack;
pub mod pack_cmd;
pub mod pit;
pub mod portfolio;
pub mod quota;
pub mod raw_archive;
pub mod reconcile;
pub mod report;
pub mod research;
pub mod research_cmd;
pub mod signals;
pub mod source_registry;
pub mod sse50;
pub mod sse50_cmd;
pub mod store;
pub mod trading_calendar;
pub mod update;
pub mod us_calendar;
pub mod valuation;
pub mod window_state;
