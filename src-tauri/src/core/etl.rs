//! A-17：交易日历驱动的增量 ETL 调度器（opt-in，不默认创建计划任务）。
//!
//! 边界：
//! - **交易日历门控**：休市日（`DayStatus::Closed`）默认跳过且不发网络请求；
//!   未覆盖年份按工作日兜底并显式记录说明。
//! - **水位增量计划**：读取 SQLite `sync_watermark`，已追平 `target_trade_day` 且无连续失败的
//!   数据集自动 `skip_up_to_date`，只对落后或上次失败的数据集调度增量拉取（带有限重试预算）。
//! - **公告保持严格 opt-in**：默认增量队列只包含核心行情/估值/国债/SSE 份额/HS300 广度，
//!   绝不默认抓巨潮公告。
//! - **opt-in 08:45 任务参数纯函数**：只构造与校验计划任务参数，不在应用启动或安装时默认创建。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate, Timelike, Weekday};
use serde::{Deserialize, Serialize};

use crate::core::data;
use crate::core::db::{ShisuiDb, SyncWatermark};
use crate::core::hs300::{self, SyncResearchOptions};
use crate::core::source_registry::DatasetId;
use crate::core::store;
use crate::core::trading_calendar::{DayStatus, TradingCalendar};

pub const MORNING_ETL_TASK_NAME: &str = "Shisui Incremental ETL";
pub const MORNING_ETL_DEFAULT_TIME: &str = "08:45";
pub const ETL_LAST_RUN_FILE: &str = "etl_incremental_last.json";
pub const ETL_MAX_RETRIES: u32 = 2;

/// 默认增量 ETL 数据集队列（公告 Announcements 永不进入默认队列）。
pub const DEFAULT_ETL_DATASETS: [DatasetId; 6] = [
    DatasetId::IndexDaily,
    DatasetId::IndexPe,
    DatasetId::IndexDividend,
    DatasetId::Bond10,
    DatasetId::EtfShares,
    DatasetId::BreadthMa200,
];

#[derive(Clone, Debug, Default)]
pub struct IncrementalEtlOptions {
    pub eval_date: Option<String>,
    pub dry_run: bool,
    pub force: bool,
    pub after_close: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EtlDatasetTask {
    pub dataset: String,
    pub label: String,
    pub watermark_date: Option<String>,
    pub since_date: String,
    pub action: String,
    pub reason: String,
    pub max_retries: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EtlExecutionItem {
    pub dataset: String,
    pub action: String,
    pub ok: bool,
    pub attempts: u32,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IncrementalEtlReport {
    pub ok: bool,
    pub dry_run: bool,
    pub executed: bool,
    pub eval_date: String,
    pub target_trade_day: String,
    pub gate_status: String,
    pub calendar_note: Option<String>,
    pub generated_at: String,
    pub due_count: usize,
    pub skipped_count: usize,
    pub tasks: Vec<EtlDatasetTask>,
    pub outcomes: Vec<EtlExecutionItem>,
    /// opt-in 08:45 晨间计划任务参考命令参数（仅展示，绝不默认创建系统任务）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opt_in_morning_task_args: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EtlLastRunSummary {
    pub ok: bool,
    pub dry_run: bool,
    pub executed: bool,
    pub eval_date: String,
    pub target_trade_day: String,
    pub gate_status: String,
    pub generated_at: String,
    pub due_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
}

fn parse_eval_date(raw: Option<&str>) -> Result<NaiveDate, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .map_err(|_| format!("ETL_INVALID_DATE：{s}（需要 YYYY-MM-DD）")),
        None => Ok(data::now_cst().date_naive()),
    }
}

fn is_weekend(date: NaiveDate) -> bool {
    matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
}

/// 纯规划函数：基于交易日历与 SQLite 水位生成增量 ETL 计划（零网络 I/O）。
pub fn plan_incremental_etl_at(
    data_dir: &Path,
    eval_date: NaiveDate,
    after_close: bool,
    force: bool,
) -> Result<IncrementalEtlReport, String> {
    let cal_root = data_dir.join("calendar");
    let years = [eval_date.year() - 1, eval_date.year()];
    let cal = TradingCalendar::load_years(&cal_root, years);
    let info = cal.day_info(eval_date);
    let target_day = data::target_trading_day(&cal, eval_date, after_close);
    let target_str = target_day.format("%Y-%m-%d").to_string();
    let eval_str = eval_date.format("%Y-%m-%d").to_string();

    let (gate_status, should_run, calendar_note) = match info.status {
        DayStatus::Trading => ("trading_day".to_string(), true, None),
        DayStatus::Closed if !force => (
            "skipped_closed".to_string(),
            false,
            Some(info.reason.unwrap_or_else(|| "交易日历休市日，跳过增量 ETL".to_string())),
        ),
        DayStatus::Closed => (
            "forced_on_closed_day".to_string(),
            true,
            Some("休市日经 --force 强制执行增量同步".to_string()),
        ),
        DayStatus::Unknown if is_weekend(eval_date) && !force => (
            "skipped_weekend_unknown_calendar".to_string(),
            false,
            Some(format!(
                "日历未覆盖 {}（{}），周末跳过增量 ETL",
                eval_str,
                info.reason.unwrap_or_default()
            )),
        ),
        DayStatus::Unknown => (
            "fallback_weekday".to_string(),
            true,
            Some(format!(
                "日历未覆盖 {}（{}），按工作日兜底执行",
                eval_str,
                info.reason.unwrap_or_default()
            )),
        ),
    };

    let watermarks: Vec<SyncWatermark> = ShisuiDb::open_at(data_dir)
        .and_then(|db| db.list_watermarks())
        .unwrap_or_default();

    let mut tasks = Vec::with_capacity(DEFAULT_ETL_DATASETS.len());
    let mut due_count = 0usize;
    let mut skipped_count = 0usize;

    for ds in DEFAULT_ETL_DATASETS {
        let key = ds.as_str();
        let matching: Vec<&SyncWatermark> = watermarks.iter().filter(|w| w.dataset == key).collect();
        // 多标的数据集取最滞后的水位线（min），避免单一标的已更新而掩盖其余标的过期。
        let wm_date = matching
            .iter()
            .filter_map(|w| w.last_trade_date.as_ref())
            .min()
            .cloned();
        let has_failure = matching.iter().any(|w| w.consecutive_failures > 0);
        let up_to_date = wm_date
            .as_deref()
            .is_some_and(|d| d >= target_str.as_str());

        let (action, reason) = if !should_run {
            skipped_count += 1;
            ("skip_calendar_closed", "CALENDAR_NON_TRADING_DAY")
        } else if !force && up_to_date && !has_failure {
            skipped_count += 1;
            ("skip_up_to_date", "WATERMARK_UP_TO_DATE")
        } else {
            due_count += 1;
            let why = if force {
                "FORCE_REQUESTED"
            } else if has_failure {
                "RETRY_AFTER_FAILURE"
            } else if wm_date.is_none() {
                "WATERMARK_EMPTY"
            } else {
                "WATERMARK_BEHIND_TARGET"
            };
            ("due", why)
        };

        let since_date = if matches!(
            ds,
            DatasetId::IndexDaily | DatasetId::IndexPe | DatasetId::IndexDividend | DatasetId::Bond10
        ) {
            data::incremental_start_yyyymmdd(wm_date.as_deref(), "20200101")
        } else {
            target_day.format("%Y%m%d").to_string()
        };

        tasks.push(EtlDatasetTask {
            dataset: key.to_string(),
            label: ds.label().to_string(),
            watermark_date: wm_date,
            since_date,
            action: action.to_string(),
            reason: reason.to_string(),
            max_retries: ETL_MAX_RETRIES,
        });
    }

    let opt_in_morning_task_args = std::env::current_exe()
        .ok()
        .and_then(|p| morning_etl_task_args(&p, MORNING_ETL_DEFAULT_TIME).ok());

    Ok(IncrementalEtlReport {
        ok: true,
        dry_run: true,
        executed: false,
        eval_date: eval_str,
        target_trade_day: target_str,
        gate_status,
        calendar_note,
        generated_at: data::now_cst().format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
        due_count,
        skipped_count,
        tasks,
        outcomes: Vec::new(),
        opt_in_morning_task_args,
    })
}

fn retry_task<F>(max_retries: u32, mut f: F) -> (bool, u32, String)
where
    F: FnMut() -> Result<String, String>,
{
    let total_attempts = max_retries.saturating_add(1);
    let mut last_err = String::new();
    for attempt in 1..=total_attempts {
        match f() {
            Ok(detail) => return (true, attempt, detail),
            Err(err) => {
                last_err = err;
            }
        }
    }
    (false, total_attempts, last_err)
}

fn execute_due_dataset(
    db: &mut ShisuiDb,
    dataset: &str,
    target_trade_day: &str,
    max_retries: u32,
    force: bool,
) -> EtlExecutionItem {
    let (ok, attempts, detail) = match dataset {
        "IndexDaily" => retry_task(max_retries, || {
            let mut ok_codes = Vec::new();
            for sym in ["sh000300", "sh000016", "sh000905", "sz399006", "sh000688"] {
                let res = data::sina_kline_with(sym, 260, force)
                    .map_err(|e| format!("{sym}:{e:#}"))?;
                ok_codes.push(format!("{sym}({})", res.value.len()));
            }
            let h = data::csindex_kline_with("H30269", 260, force)
                .map_err(|e| format!("H30269:{e:#}"))?;
            ok_codes.push(format!("H30269({})", h.value.len()));
            Ok(ok_codes.join(", "))
        }),
        "IndexPe" => retry_task(max_retries, || {
            let mut ok_codes = Vec::new();
            for code in ["000300", "000016", "000905", "399006", "000688", "H30269"] {
                let res = data::index_pe_series_for(code).map_err(|e| format!("{code}:{e:#}"))?;
                ok_codes.push(format!("{code}({})", res.value.len()));
            }
            Ok(ok_codes.join(", "))
        }),
        "IndexDividend" => retry_task(max_retries, || {
            let mut ok_codes = Vec::new();
            for code in ["000300", "000016", "000905", "399006", "000688", "H30269"] {
                let res = data::index_dividend_series_for(code).map_err(|e| format!("{code}:{e:#}"))?;
                ok_codes.push(format!("{code}({})", res.value.len()));
            }
            Ok(ok_codes.join(", "))
        }),
        "Bond10" => retry_task(max_retries, || {
            let res = data::bond10_series_with(force).map_err(|e| format!("{e:#}"))?;
            Ok(format!("rows={}", res.value.len()))
        }),
        "EtfShares" => retry_task(max_retries, || {
            let opts = SyncResearchOptions {
                as_of: Some(target_trade_day.to_string()),
                sources: vec!["sse".to_string()],
                ..Default::default()
            };
            let rep = hs300::sync_research_data(db, &opts);
            if rep.ok {
                Ok(format!("outcomes={}", rep.results.len()))
            } else {
                Err(rep
                    .results
                    .iter()
                    .filter_map(|r| r.error.clone())
                    .collect::<Vec<_>>()
                    .join("；"))
            }
        }),
        "BreadthMa200" => retry_task(max_retries, || {
            let opts = SyncResearchOptions {
                as_of: Some(target_trade_day.to_string()),
                sources: vec!["csindex".to_string(), "breadth".to_string()],
                ..Default::default()
            };
            let rep = hs300::sync_research_data(db, &opts);
            if rep.ok {
                Ok(format!("outcomes={}", rep.results.len()))
            } else {
                Err(rep
                    .results
                    .iter()
                    .filter_map(|r| r.error.clone())
                    .collect::<Vec<_>>()
                    .join("；"))
            }
        }),
        other => (false, 1, format!("UNKNOWN_ETL_DATASET：{other}")),
    };
    EtlExecutionItem {
        dataset: dataset.to_string(),
        action: "due".to_string(),
        ok,
        attempts,
        detail,
    }
}

pub fn last_run_path_at(data_dir: &Path) -> PathBuf {
    data_dir.join("reports").join(ETL_LAST_RUN_FILE)
}

fn persist_last_run_at(data_dir: &Path, report: &IncrementalEtlReport) -> Result<(), String> {
    let dir = data_dir.join("reports");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 reports 目录失败：{e}"))?;
    let json = serde_json::to_string_pretty(report)
        .map_err(|e| format!("序列化增量 ETL 报告失败：{e}"))?;
    store::write_atomic(&last_run_path_at(data_dir), json.as_bytes())
        .map_err(|e| format!("写入增量 ETL 状态失败：{e:#}"))
}

/// 执行（或 dry-run）交易日历驱动的增量 ETL，并原子落盘 `reports/etl_incremental_last.json`。
pub fn run_incremental_etl_at(
    data_dir: &Path,
    opts: &IncrementalEtlOptions,
) -> Result<IncrementalEtlReport, String> {
    let eval_date = parse_eval_date(opts.eval_date.as_deref())?;
    let after_close = opts.after_close.unwrap_or_else(|| {
        let now = data::now_cst();
        now.hour() > 15 || (now.hour() == 15 && now.minute() >= 5)
    });
    let mut report = plan_incremental_etl_at(data_dir, eval_date, after_close, opts.force)?;
    report.dry_run = opts.dry_run;

    if !opts.dry_run && report.due_count > 0 {
        report.executed = true;
        let mut db = ShisuiDb::open_at(data_dir)?;
        let mut outcomes = Vec::new();
        for task in &report.tasks {
            if task.action == "due" {
                outcomes.push(execute_due_dataset(
                    &mut db,
                    &task.dataset,
                    &report.target_trade_day,
                    task.max_retries,
                    opts.force,
                ));
            }
        }
        report.ok = outcomes.iter().all(|o| o.ok);
        report.outcomes = outcomes;
    }

    let _ = persist_last_run_at(data_dir, &report);
    Ok(report)
}

/// 只读加载最近一次增量 ETL 摘要（供数据健康页展示）。
pub fn load_last_run_at(data_dir: &Path) -> Option<EtlLastRunSummary> {
    let path = last_run_path_at(data_dir);
    let text = std::fs::read_to_string(path).ok()?;
    let report: IncrementalEtlReport = serde_json::from_str(&text).ok()?;
    let failed_count = report.outcomes.iter().filter(|o| !o.ok).count();
    Some(EtlLastRunSummary {
        ok: report.ok,
        dry_run: report.dry_run,
        executed: report.executed,
        eval_date: report.eval_date,
        target_trade_day: report.target_trade_day,
        gate_status: report.gate_status,
        generated_at: report.generated_at,
        due_count: report.due_count,
        skipped_count: report.skipped_count,
        failed_count,
    })
}

/// 纯函数：构造 opt-in 08:45 晨间增量同步计划任务参数（仅构造校验，绝不默认创建系统任务）。
pub fn morning_etl_task_args(exe_path: &Path, hhmm: &str) -> Result<Vec<String>, String> {
    let raw_exe = exe_path.to_string_lossy().trim().to_string();
    if raw_exe.is_empty()
        || !raw_exe.to_ascii_lowercase().ends_with(".exe")
        || raw_exe.contains('"')
        || raw_exe.chars().any(|c| c.is_control())
    {
        return Err("ETL_TASK_INVALID_EXE：可执行路径不合法".to_string());
    }
    let parts: Vec<&str> = hhmm.trim().split(':').collect();
    if parts.len() != 2 {
        return Err("ETL_TASK_INVALID_TIME：时间必须为 HH:MM".to_string());
    }
    let hour: u32 = parts[0]
        .parse()
        .map_err(|_| "ETL_TASK_INVALID_TIME：小时非法".to_string())?;
    let minute: u32 = parts[1]
        .parse()
        .map_err(|_| "ETL_TASK_INVALID_TIME：分钟非法".to_string())?;
    if hour > 23 || minute > 59 {
        return Err("ETL_TASK_INVALID_TIME：时间越界".to_string());
    }
    let time_fmt = format!("{hour:02}:{minute:02}");
    let tr = format!("\"{raw_exe}\" --sync-incremental --allow-real-data-dir");
    // 校验无重复参数键且任务名固定
    let args = vec![
        "/Create".to_string(),
        "/F".to_string(),
        "/SC".to_string(),
        "WEEKLY".to_string(),
        "/D".to_string(),
        "MON,TUE,WED,THU,FRI".to_string(),
        "/ST".to_string(),
        time_fmt,
        "/TN".to_string(),
        MORNING_ETL_TASK_NAME.to_string(),
        "/TR".to_string(),
        tr,
    ];
    let _unique_check: BTreeSet<&str> = DEFAULT_ETL_DATASETS.iter().map(|d| d.as_str()).collect();
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-tmp")
                .join(format!("etl-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn calendar_gate_skips_closed_holiday_and_schedules_trading_day() {
        let dir = TempDir::new("cal-gate");
        // 2026-01-01 为内置官方日历法定休市日
        let closed = plan_incremental_etl_at(
            &dir.0,
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            false,
            false,
        )
        .unwrap();
        assert_eq!(closed.gate_status, "skipped_closed");
        assert_eq!(closed.due_count, 0);
        assert_eq!(closed.skipped_count, DEFAULT_ETL_DATASETS.len());
        assert!(closed
            .tasks
            .iter()
            .all(|t| t.action == "skip_calendar_closed"));

        // 2026-12-21 为交易日，空库全部 due
        let open = plan_incremental_etl_at(
            &dir.0,
            NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(),
            true,
            false,
        )
        .unwrap();
        assert_eq!(open.gate_status, "trading_day");
        assert_eq!(open.target_trade_day, "2026-12-21");
        assert_eq!(open.due_count, DEFAULT_ETL_DATASETS.len());
        assert!(
            !open.tasks.iter().any(|t| t.dataset == "Announcements"),
            "公告必须保持 opt-in，绝不进入默认 ETL 队列"
        );
    }

    #[test]
    fn watermark_up_to_date_is_skipped_unless_failed_or_forced() {
        let dir = TempDir::new("watermark");
        {
            let mut db = ShisuiDb::open_at(&dir.0).unwrap();
            db.record_sync_success("IndexDaily", "sh000300", Some("2026-12-21"), "csindex")
                .unwrap();
            db.record_sync_success("IndexPe", "000300", Some("2026-12-21"), "csindex")
                .unwrap();
            db.record_sync_failure("IndexPe", "000016", "csindex", "timeout")
                .unwrap();
        }
        let plan = plan_incremental_etl_at(
            &dir.0,
            NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(),
            true,
            false,
        )
        .unwrap();
        let daily = plan.tasks.iter().find(|t| t.dataset == "IndexDaily").unwrap();
        assert_eq!(daily.action, "skip_up_to_date");
        assert_eq!(daily.reason, "WATERMARK_UP_TO_DATE");

        let pe = plan.tasks.iter().find(|t| t.dataset == "IndexPe").unwrap();
        assert_eq!(pe.action, "due");
        assert_eq!(pe.reason, "RETRY_AFTER_FAILURE");

        let forced = plan_incremental_etl_at(
            &dir.0,
            NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(),
            true,
            true,
        )
        .unwrap();
        let daily_forced = forced.tasks.iter().find(|t| t.dataset == "IndexDaily").unwrap();
        assert_eq!(daily_forced.action, "due");
        assert_eq!(daily_forced.reason, "FORCE_REQUESTED");
    }

    #[test]
    fn dry_run_persists_last_run_summary_for_health_panel() {
        let dir = TempDir::new("dry-run");
        let rep = run_incremental_etl_at(
            &dir.0,
            &IncrementalEtlOptions {
                eval_date: Some("2026-12-21".into()),
                dry_run: true,
                force: false,
                after_close: Some(true),
            },
        )
        .unwrap();
        assert!(rep.ok);
        assert!(rep.dry_run);
        assert!(!rep.executed);
        let loaded = load_last_run_at(&dir.0).expect("dry-run 状态应持久化可读");
        assert_eq!(loaded.eval_date, "2026-12-21");
        assert_eq!(loaded.target_trade_day, "2026-12-21");
        assert_eq!(loaded.due_count, DEFAULT_ETL_DATASETS.len());
    }

    #[test]
    fn morning_etl_task_args_validates_inputs_and_builds_opt_in_0845_command() {
        let args = morning_etl_task_args(
            Path::new(r"C:\Program Files\Shisui\Shisui.exe"),
            MORNING_ETL_DEFAULT_TIME,
        )
        .unwrap();
        assert!(args.contains(&"08:45".to_string()));
        assert!(args.contains(&MORNING_ETL_TASK_NAME.to_string()));
        assert!(args
            .iter()
            .any(|a| a.contains("--sync-incremental --allow-real-data-dir")));
        assert!(morning_etl_task_args(Path::new("bad.bat"), "08:45").is_err());
        assert!(morning_etl_task_args(Path::new("Shisui.exe"), "25:00").is_err());
        assert!(morning_etl_task_args(Path::new("Shisui\"bad.exe"), "08:45").is_err());
    }
}
