//! 个股 3–5 年多期财报自动抓取与 `FinancialSeries` 组装（Phase 1.3 + Phase 2/3）。
//!
//! 主源：东方财富 F10（`RPT_DMSK_FN_INCOME` / `CASHFLOW` / `BALANCE` /
//! `RPT_F10_FINANCE_MAINFINADATA` / `RPT_SHAREBONUS_DET`）；
//! 备源：巨潮资讯（`cninfo`）；全源失败时自动回退本地 SQLite `stock_financials` 并标记 `stale = true`。
//! 缺失字段严格保留 `None`（SQLite `NULL`），绝不以 0 填充；强保留 `disclosed_at`（公告日）。

use crate::core::data::{http_text, normalize_date};
use crate::core::db::ShisuiDb;
use crate::core::research::{
    build_stock_series_snapshot, compute_financials, compute_multi_period_quality,
    is_financial_industry, FinancialMetrics, FinancialReport, FinancialSeries, FinancialValue,
    MultiPeriodQualityMetrics, FINANCIAL_VERSION,
};
use crate::core::source_registry::{DatasetId, SourceRouter};
use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const EM_REFERER: &str = "https://emweb.securities.eastmoney.com/";

#[derive(Clone, Debug, Serialize)]
pub struct StockFinancialsFetchResult {
    pub series: FinancialSeries,
    pub latest_report: Option<FinancialReport>,
    pub metrics: FinancialMetrics,
    pub multi_period_metrics: MultiPeriodQualityMetrics,
    pub source: String,
    pub stale: bool,
    pub degraded_note: Option<String>,
}

pub fn normalize_stock_code(code: &str) -> Result<(String, &'static str, &'static str)> {
    let digits: String = code.trim().chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 6 {
        return Err(anyhow!("无效股票代码（需 6 位数字）：{code}"));
    }
    let (market, em_prefix) = if digits.starts_with('6') {
        ("SH", "1")
    } else if digits.starts_with('0') || digits.starts_with('3') {
        ("SZ", "0")
    } else if digits.starts_with('8') || digits.starts_with('4') || digits.starts_with("92") {
        ("BJ", "0")
    } else {
        ("SZ", "0")
    };
    Ok((digits, market, em_prefix))
}

fn em_report_url(report_name: &str, code: &str, sort_col: &str, page_size: usize) -> String {
    format!(
        "https://datacenter-web.eastmoney.com/api/data/v1/get?reportName={report_name}&columns=ALL&filter=(SECURITY_CODE%3D%22{code}%22)&sortColumns={sort_col}&sortTypes=-1&pageNumber=1&pageSize={page_size}"
    )
}

fn json_f64_field(row: &Value, keys: &[&str]) -> Option<f64> {
    for k in keys {
        if let Some(v) = row.get(*k) {
            if let Some(f) = v.as_f64().filter(|x| x.is_finite()) {
                return Some(f);
            }
            if let Some(s) = v.as_str() {
                if let Ok(f) = s.trim().parse::<f64>() {
                    if f.is_finite() {
                        return Some(f);
                    }
                }
            }
        }
    }
    None
}

fn json_str_field(row: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(s) = row.get(*k).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() && trimmed != "-" && trimmed != "--" {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn data_rows(text: &str) -> Result<Vec<Value>> {
    let v: Value = serde_json::from_str(text).map_err(|e| anyhow!("财报 JSON 解析失败：{e}"))?;
    if v.get("success").and_then(|x| x.as_bool()) == Some(false) {
        let msg = v.get("message").and_then(|x| x.as_str()).unwrap_or("unknown");
        return Err(anyhow!("东财财报接口返回失败：{msg}"));
    }
    match v.get("result") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(res) => match res.get("data") {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(arr)) => Ok(arr.clone()),
            Some(_) => Err(anyhow!("东财财报接口 result.data 非数组")),
        },
    }
}

#[derive(Clone, Debug, Default)]
pub struct StockMeta {
    pub company: Option<String>,
    pub industry: Option<String>,
}

pub fn parse_stock_quote_meta(text: &str) -> StockMeta {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return StockMeta::default();
    };
    let Some(data) = v.get("data") else {
        return StockMeta::default();
    };
    StockMeta {
        company: json_str_field(data, &["f58"]),
        industry: json_str_field(data, &["f127"]),
    }
}

#[derive(Clone, Debug, Default)]
struct MergedPeriod {
    company: Option<String>,
    industry: Option<String>,
    org_type: Option<String>,
    disclosed_dates: Vec<String>,
    report_type_label: Option<String>,
    revenue: Option<f64>,
    net_profit: Option<f64>,
    operating_cash_flow: Option<f64>,
    capex: Option<f64>,
    equity: Option<f64>,
    total_assets: Option<f64>,
    total_liabilities: Option<f64>,
    total_shares: Option<f64>,
    roe_pct: Option<f64>,
    dividend_per_share: Option<f64>,
    seen_bonus_profiles: BTreeSet<String>,
}

fn merge_disclosed(entry: &mut MergedPeriod, period: &str, raw_notice: Option<String>) {
    let Some(raw) = raw_notice else { return };
    let d = normalize_date(&raw);
    if d.len() == 10 && d.as_str() >= period {
        entry.disclosed_dates.push(d);
    }
}

fn put_field(fields: &mut BTreeMap<String, FinancialValue>, key: &str, val: Option<f64>) {
    if let Some(v) = val.filter(|x| x.is_finite()) {
        fields.insert(
            key.to_string(),
            FinancialValue {
                value: Some(v),
                raw: format!("{v}"),
                page: None,
            },
        );
    }
}

/// 纯解析东方财富 F10 五张表 JSON 为多期 `FinancialSeries`（生产与测试共用，绝不以 0 填缺失值）。
#[allow(clippy::too_many_arguments)]
pub fn parse_eastmoney_financial_bundle(
    code: &str,
    market: &str,
    years: u8,
    income_json: &str,
    cashflow_json: &str,
    balance_json: &str,
    main_json: &str,
    bonus_json: Option<&str>,
    meta: Option<StockMeta>,
) -> Result<FinancialSeries> {
    let income_rows = data_rows(income_json).map_err(|e| anyhow!("利润表解析失败：{e}"))?;
    let cashflow_rows = data_rows(cashflow_json).map_err(|e| anyhow!("现金流表解析失败：{e}"))?;
    let balance_rows = data_rows(balance_json).map_err(|e| anyhow!("资产负债表解析失败：{e}"))?;
    let main_rows = data_rows(main_json).map_err(|e| anyhow!("主要指标解析失败：{e}"))?;
    let bonus_rows = bonus_json
        .and_then(|t| data_rows(t).ok())
        .unwrap_or_default();

    let mut periods: BTreeMap<String, MergedPeriod> = BTreeMap::new();
    let mut global_company = meta.as_ref().and_then(|m| m.company.clone());
    let mut global_industry = meta.as_ref().and_then(|m| m.industry.clone());

    for row in &income_rows {
        let Some(period) = json_str_field(row, &["REPORT_DATE"]).map(|s| normalize_date(&s)) else {
            continue;
        };
        if period.len() != 10 {
            continue;
        }
        if global_company.is_none() {
            global_company = json_str_field(row, &["SECURITY_NAME_ABBR"]);
        }
        if global_industry.is_none() {
            global_industry = json_str_field(row, &["INDUSTRY_NAME"]);
        }
        let e = periods.entry(period.clone()).or_default();
        e.company = json_str_field(row, &["SECURITY_NAME_ABBR"]).or_else(|| e.company.clone());
        e.industry = json_str_field(row, &["INDUSTRY_NAME"]).or_else(|| e.industry.clone());
        merge_disclosed(e, &period, json_str_field(row, &["NOTICE_DATE"]));
        e.revenue = json_f64_field(row, &["TOTAL_OPERATE_INCOME", "OPERATE_INCOME"]).or(e.revenue);
        e.net_profit = json_f64_field(row, &["PARENT_NETPROFIT", "NETPROFIT"]).or(e.net_profit);
    }

    for row in &cashflow_rows {
        let Some(period) = json_str_field(row, &["REPORT_DATE"]).map(|s| normalize_date(&s)) else {
            continue;
        };
        if period.len() != 10 {
            continue;
        }
        let e = periods.entry(period.clone()).or_default();
        merge_disclosed(e, &period, json_str_field(row, &["NOTICE_DATE"]));
        e.operating_cash_flow =
            json_f64_field(row, &["NETCASH_OPERATE"]).or(e.operating_cash_flow);
        // 资本开支采用“购建固定资产、无形资产和其他长期资产支付的现金”，保留正支出绝对口径。
        e.capex = json_f64_field(row, &["CONSTRUCT_LONG_ASSET"])
            .map(f64::abs)
            .or(e.capex);
    }

    for row in &balance_rows {
        let Some(period) = json_str_field(row, &["REPORT_DATE"]).map(|s| normalize_date(&s)) else {
            continue;
        };
        if period.len() != 10 {
            continue;
        }
        let e = periods.entry(period.clone()).or_default();
        merge_disclosed(e, &period, json_str_field(row, &["NOTICE_DATE"]));
        e.equity =
            json_f64_field(row, &["TOTAL_PARENT_EQUITY", "TOTAL_EQUITY"]).or(e.equity);
        e.total_assets = json_f64_field(row, &["TOTAL_ASSETS"]).or(e.total_assets);
        e.total_liabilities =
            json_f64_field(row, &["TOTAL_LIABILITIES"]).or(e.total_liabilities);
        e.total_shares = json_f64_field(row, &["SHARE_CAPITAL"])
            .filter(|s| *s > 0.0)
            .or(e.total_shares);
    }

    for row in &main_rows {
        let Some(period) = json_str_field(row, &["REPORT_DATE"]).map(|s| normalize_date(&s)) else {
            continue;
        };
        if period.len() != 10 {
            continue;
        }
        if global_company.is_none() {
            global_company = json_str_field(row, &["SECURITY_NAME_ABBR"]);
        }
        if global_industry.is_none() {
            global_industry = json_str_field(row, &["ORG_TYPE"]);
        }
        let e = periods.entry(period.clone()).or_default();
        merge_disclosed(e, &period, json_str_field(row, &["NOTICE_DATE"]));
        e.report_type_label =
            json_str_field(row, &["REPORT_TYPE"]).or_else(|| e.report_type_label.clone());
        e.org_type = json_str_field(row, &["ORG_TYPE"]).or_else(|| e.org_type.clone());
        e.revenue = json_f64_field(row, &["TOTALOPERATEREVE"]).or(e.revenue);
        e.net_profit = json_f64_field(row, &["PARENTNETPROFIT"]).or(e.net_profit);
        e.roe_pct = json_f64_field(row, &["ROEJQ", "ROEKCJQ"]).or(e.roe_pct);
    }

    for row in &bonus_rows {
        let Some(period) = json_str_field(row, &["REPORT_DATE"]).map(|s| normalize_date(&s)) else {
            continue;
        };
        if period.len() != 10 {
            continue;
        }
        let Some(e) = periods.get_mut(&period) else {
            continue;
        };
        if let Some(sh) = json_f64_field(row, &["TOTAL_SHARES"]).filter(|s| *s > 0.0) {
            e.total_shares = Some(sh);
        }
        if let Some(bonus10) = json_f64_field(row, &["PRETAX_BONUS_RMB"]).filter(|b| *b >= 0.0) {
            let prof_key = json_str_field(row, &["IMPL_PLAN_PROFILE"])
                .unwrap_or_else(|| format!("{bonus10:.6}"));
            if e.seen_bonus_profiles.insert(prof_key) {
                let dps = bonus10 / 10.0;
                e.dividend_per_share = Some(e.dividend_per_share.unwrap_or(0.0) + dps);
            }
        }
    }

    if periods.is_empty() {
        return Err(anyhow!("未获取到 {code} 的任何财报期数据"));
    }

    let years_keep = (years as usize).clamp(1, 10);
    let mut annual_keys: Vec<String> = periods
        .keys()
        .filter(|p| p.ends_with("-12-31"))
        .cloned()
        .collect();
    if annual_keys.len() > years_keep {
        annual_keys = annual_keys.split_off(annual_keys.len() - years_keep);
    }
    let latest_annual = annual_keys.last().cloned().unwrap_or_default();
    let latest_overall = periods.keys().next_back().cloned().unwrap_or_default();

    let mut selected_keys = annual_keys;
    if !latest_overall.is_empty() && latest_overall > latest_annual {
        selected_keys.push(latest_overall);
    }
    if selected_keys.is_empty() {
        selected_keys = periods
            .keys()
            .rev()
            .take(years_keep)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
    }

    let company_name = global_company.unwrap_or_else(|| code.to_string());
    let industry_name = global_industry;
    let is_fin = is_financial_industry(industry_name.as_deref(), None);

    let mut reports = Vec::with_capacity(selected_keys.len());
    for period in selected_keys {
        let Some(p) = periods.get(&period) else {
            continue;
        };
        let disclosed_at = p
            .disclosed_dates
            .iter()
            .max()
            .cloned()
            .unwrap_or_default();
        let row_industry = p.industry.clone().or_else(|| industry_name.clone());
        let row_is_fin = is_financial_industry(row_industry.as_deref(), None)
            || is_financial_industry(p.org_type.as_deref(), None);
        let total_shares = p.total_shares;
        // 东财 ROEJQ/ROEKCJQ 已为百分点数（如 36.50 表示 36.50%），与 research.rs / sse50.rs / db.rs 规范一致。
        let roe_pct = p.roe_pct.filter(|v| v.is_finite());
        let dividend_cash = match (p.dividend_per_share, total_shares) {
            (Some(dps), Some(sh)) if dps.is_finite() && sh.is_finite() => Some(dps * sh),
            _ => None,
        };

        let mut fields = BTreeMap::new();
        put_field(&mut fields, "revenue", p.revenue);
        put_field(&mut fields, "net_profit", p.net_profit);
        put_field(&mut fields, "operating_cash_flow", p.operating_cash_flow);
        put_field(&mut fields, "capex", p.capex);
        put_field(&mut fields, "equity", p.equity);
        put_field(&mut fields, "total_assets", p.total_assets);
        put_field(&mut fields, "total_liabilities", p.total_liabilities);
        put_field(&mut fields, "total_shares", total_shares);
        put_field(&mut fields, "dividend_per_share", p.dividend_per_share);
        put_field(&mut fields, "roe", roe_pct);

        // 与数据库共用按报告期推导的规范枚举，供应商中文标签只作解析线索。
        let report_version = crate::core::db::infer_report_type(&period).to_string();

        reports.push(FinancialReport {
            version: FINANCIAL_VERSION.to_string(),
            code: code.to_string(),
            market: market.to_string(),
            company: p.company.clone().unwrap_or_else(|| company_name.clone()),
            period: period.clone(),
            disclosed_at,
            report_version,
            currency: "CNY".to_string(),
            unit: "元".to_string(),
            scope: "consolidated".to_string(),
            announcement_url: "eastmoney:F10".to_string(),
            normalized: true,
            industry: row_industry,
            is_financial_sector: Some(row_is_fin),
            roe: roe_pct,
            dividend_cash,
            total_shares,
            fields,
            notes: vec!["东方财富 F10 合并报表自动抓取；缺失字段保留空值不填 0。".to_string()],
        });
    }

    Ok(FinancialSeries {
        code: code.to_string(),
        name: company_name,
        industry: industry_name,
        is_financial_sector: Some(is_fin),
        reports,
    })
}

/// 四张核心报表必须全部获取成功；任一失败即视为不完整抓取，返回 Err 让路由器降级，
/// 绝不把空表合成的默认报告写进本地库（否则整行 UPSERT 会清掉旧完整值）。
fn require_complete_statements(
    income: std::result::Result<String, anyhow::Error>,
    cash: std::result::Result<String, anyhow::Error>,
    balance: std::result::Result<String, anyhow::Error>,
    main: std::result::Result<String, anyhow::Error>,
) -> std::result::Result<(String, String, String, String), String> {
    let describe = |label: &str, e: anyhow::Error| format!("{label}获取失败（不完整，不落库）：{e:#}");
    Ok((
        income.map_err(|e| describe("利润表", e))?,
        cash.map_err(|e| describe("现金流表", e))?,
        balance.map_err(|e| describe("资产负债表", e))?,
        main.map_err(|e| describe("主要指标", e))?,
    ))
}

fn fetch_eastmoney_financials_online(code: &str, market: &str, em_prefix: &str, years: u8) -> Result<(FinancialSeries, bool)> {
    let page_size = ((years as usize).clamp(1, 10) * 4 + 8).min(48);
    let income_url = em_report_url("RPT_DMSK_FN_INCOME", code, "REPORT_DATE", page_size);
    let cash_url = em_report_url("RPT_DMSK_FN_CASHFLOW", code, "REPORT_DATE", page_size);
    let bal_url = em_report_url("RPT_DMSK_FN_BALANCE", code, "REPORT_DATE", page_size);
    let main_url = em_report_url("RPT_F10_FINANCE_MAINFINADATA", code, "REPORT_DATE", page_size);
    let bonus_url = em_report_url("RPT_SHAREBONUS_DET", code, "REPORT_DATE", page_size);
    let meta_url = format!(
        "https://push2.eastmoney.com/api/qt/stock/get?secid={em_prefix}.{code}&fields=f57,f58,f127"
    );

    let (income_res, cash_res, bal_res, main_res, bonus_res, meta_res) = std::thread::scope(|s| {
        let h_inc = s.spawn(|| {
            http_text(&income_url, Some(EM_REFERER), "eastmoney_f10", DatasetId::StockFinancials)
        });
        let h_cash = s.spawn(|| {
            http_text(&cash_url, Some(EM_REFERER), "eastmoney_f10", DatasetId::StockFinancials)
        });
        let h_bal = s.spawn(|| {
            http_text(&bal_url, Some(EM_REFERER), "eastmoney_f10", DatasetId::StockFinancials)
        });
        let h_main = s.spawn(|| {
            http_text(&main_url, Some(EM_REFERER), "eastmoney_f10", DatasetId::StockFinancials)
        });
        let h_bonus = s.spawn(|| {
            http_text(&bonus_url, Some(EM_REFERER), "eastmoney_f10", DatasetId::StockFinancials)
        });
        let h_meta = s.spawn(|| {
            http_text(&meta_url, Some("https://quote.eastmoney.com/"), "eastmoney_f10", DatasetId::StockFinancials)
        });
        (
            h_inc.join().unwrap_or_else(|_| Err(anyhow!("利润表线程异常"))),
            h_cash.join().unwrap_or_else(|_| Err(anyhow!("现金流线程异常"))),
            h_bal.join().unwrap_or_else(|_| Err(anyhow!("资产负债表线程异常"))),
            h_main.join().unwrap_or_else(|_| Err(anyhow!("主要指标线程异常"))),
            h_bonus.join().unwrap_or_else(|_| Err(anyhow!("分红表线程异常"))),
            h_meta.join().unwrap_or_else(|_| Err(anyhow!("股票元数据线程异常"))),
        )
    });

    let (income_json, cash_json, bal_json, main_json) =
        require_complete_statements(income_res, cash_res, bal_res, main_res)
            .map_err(|e| anyhow!(e))?;
    let bonus_available = bonus_res.is_ok();
    let bonus_json = bonus_res.ok();
    let meta = meta_res.ok().map(|t| parse_stock_quote_meta(&t));

    parse_eastmoney_financial_bundle(
        code,
        market,
        years,
        &income_json,
        &cash_json,
        &bal_json,
        &main_json,
        bonus_json.as_deref(),
        meta,
    )
    .map(|series| (series, bonus_available))
}

fn fetch_cninfo_financials_online(code: &str) -> Result<FinancialSeries> {
    // 巨潮资讯个股基本信息备源（无完整财报接口凭据时只做连通校验与基本信息备查，不伪造财报数值）。
    let url = format!("https://webapi.cninfo.com.cn/api/sysapi/p_sysapi1018?scode={code}");
    let text = http_text(
        &url,
        Some("https://webapi.cninfo.com.cn/"),
        "cninfo",
        DatasetId::StockFinancials,
    )?;
    let v: Value = serde_json::from_str(&text)?;
    let count = v
        .get("records")
        .and_then(|x| x.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    if count == 0 {
        return Err(anyhow!("cninfo 无 {code} 多期财报数据（需要登录凭据或无记录）"));
    }
    Err(anyhow!("cninfo 仅提供元数据校验，完整三大表由本地库兜底"))
}

pub fn fetch_stock_financials_at(
    data_dir: &std::path::Path,
    code: &str,
    years: Option<u8>,
) -> Result<StockFinancialsFetchResult, String> {
    let (norm_code, market, em_prefix) =
        normalize_stock_code(code).map_err(|e| format!("{e}"))?;
    let years_n = years.unwrap_or(5).clamp(1, 10);
    fetch_stock_financials_with_bundle_fetcher(
        data_dir,
        &norm_code,
        SourceRouter::global(),
        |src| match src {
            "eastmoney_f10" => {
                fetch_eastmoney_financials_online(&norm_code, market, em_prefix, years_n)
                    .map_err(|e| format!("{e:#}"))
            }
            "cninfo" => fetch_cninfo_financials_online(&norm_code)
                .map(|s| (s, false))
                .map_err(|e| format!("{e:#}")),
            other => Err(format!("未知财报源：{other}")),
        },
    )
}

#[cfg(test)]
fn fetch_stock_financials_with_fetcher<F>(
    data_dir: &std::path::Path,
    norm_code: &str,
    router: &SourceRouter,
    mut try_source: F,
) -> Result<StockFinancialsFetchResult, String>
where
    F: FnMut(&str) -> Result<FinancialSeries, String>,
{
    let eval_date = crate::core::data::now_cst().format("%Y-%m-%d").to_string();
    fetch_stock_financials_with_bundle_fetcher_eval(
        data_dir,
        norm_code,
        router,
        &eval_date,
        |src| try_source(src).map(|s| (s, true)),
    )
}

#[cfg(test)]
fn fetch_stock_financials_with_fetcher_eval<F>(
    data_dir: &std::path::Path,
    norm_code: &str,
    router: &SourceRouter,
    eval_date: &str,
    mut try_source: F,
) -> Result<StockFinancialsFetchResult, String>
where
    F: FnMut(&str) -> Result<FinancialSeries, String>,
{
    fetch_stock_financials_with_bundle_fetcher_eval(
        data_dir,
        norm_code,
        router,
        eval_date,
        |src| try_source(src).map(|s| (s, true)),
    )
}

fn fetch_stock_financials_with_bundle_fetcher<F>(
    data_dir: &std::path::Path,
    norm_code: &str,
    router: &SourceRouter,
    try_source: F,
) -> Result<StockFinancialsFetchResult, String>
where
    F: FnMut(&str) -> Result<(FinancialSeries, bool), String>,
{
    let eval_date = crate::core::data::now_cst().format("%Y-%m-%d").to_string();
    fetch_stock_financials_with_bundle_fetcher_eval(data_dir, norm_code, router, &eval_date, try_source)
}

fn fetch_stock_financials_with_bundle_fetcher_eval<F>(
    data_dir: &std::path::Path,
    norm_code: &str,
    router: &SourceRouter,
    eval_date: &str,
    mut try_source: F,
) -> Result<StockFinancialsFetchResult, String>
where
    F: FnMut(&str) -> Result<(FinancialSeries, bool), String>,
{
    let mut bonus_available_by_source: BTreeMap<String, bool> = BTreeMap::new();
    let outcome = router.route(
        DatasetId::StockFinancials,
        norm_code,
        None,
        |src| {
            try_source(src).map(|(series, bonus_ok)| {
                bonus_available_by_source.insert(src.to_string(), bonus_ok);
                series
            })
        },
        || {
            let db = ShisuiDb::open_at(data_dir)?;
            let mut series = db.query_stock_financials(norm_code, None)?;
            // DB 降级仍走与实盘相同的 filter_as_of(eval, false)：未来披露硬剔除，
            // 缺失披露日在 live 模式下保留（警告）而严格回测由上层再排除。
            let (visible, _warnings) = series.filter_as_of(eval_date, false);
            series.reports = visible;
            if series.reports.is_empty() {
                return Ok(None);
            }
            let latest = series
                .reports
                .last()
                .map(|r| r.period.clone())
                .unwrap_or_default();
            Ok(Some((series, latest)))
        },
    )?;

    let mut series = outcome.value;
    // 在线抓取与 DB 回退统一经过 PIT 过滤后再入库/返回；latest_report 与 metrics
    // 只来自可见报告，绝不从过滤前的 reports.last() 取值。
    let (visible_reports, _warnings) = series.filter_as_of(eval_date, false);
    series.reports = visible_reports;

    if !outcome.stale {
        if let Ok(mut db) = ShisuiDb::open_at(data_dir) {
            let bonus_available = bonus_available_by_source
                .get(&outcome.active_source)
                .copied()
                .unwrap_or(false);
            let _ = db.upsert_stock_financials_with_options(
                &series.reports,
                &outcome.active_source,
                !bonus_available,
            );
            let max_period = series.reports.last().map(|r| r.period.as_str());
            let _ = db.record_sync_success(
                DatasetId::StockFinancials.as_str(),
                norm_code,
                max_period,
                &outcome.active_source,
            );
        }
    } else if let Ok(mut db) = ShisuiDb::open_at(data_dir) {
        let _ = db.record_sync_failure(
            DatasetId::StockFinancials.as_str(),
            norm_code,
            &outcome.active_source,
            outcome.degraded_note.as_deref().unwrap_or("ALL_ONLINE_SOURCES_FAILED"),
        );
    }

    let latest_report = series.reports.last().cloned();
    let metrics = latest_report
        .as_ref()
        .map(compute_financials)
        .unwrap_or_default();
    let multi_period_metrics = compute_multi_period_quality(&series, eval_date, false);

    // 验证 build_stock_series_snapshot 也能无缝使用（保持内部一致性）。
    let _snapshot_check = build_stock_series_snapshot(&series, eval_date, false, None);

    Ok(StockFinancialsFetchResult {
        series,
        latest_report,
        metrics,
        multi_period_metrics,
        source: outcome.active_source,
        stale: outcome.stale,
        degraded_note: outcome.degraded_note,
    })
}

pub fn fetch_stock_financials(code: &str, years: Option<u8>) -> Result<StockFinancialsFetchResult, String> {
    fetch_stock_financials_at(&crate::core::store::data_dir(), code, years)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_600519_series() -> FinancialSeries {
        let income = r#"{"success":true,"result":{"data":[
            {"SECURITY_CODE":"600519","SECURITY_NAME_ABBR":"贵州茅台","INDUSTRY_NAME":"白酒Ⅱ","REPORT_DATE":"2026-09-30 00:00:00","NOTICE_DATE":"2026-10-31 00:00:00","TOTAL_OPERATE_INCOME":133283652508.95,"PARENT_NETPROFIT":64467425981.95},
            {"SECURITY_CODE":"600519","SECURITY_NAME_ABBR":"贵州茅台","INDUSTRY_NAME":"白酒Ⅱ","REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-04-03 00:00:00","TOTAL_OPERATE_INCOME":185000000000.0,"PARENT_NETPROFIT":90000000000.0},
            {"SECURITY_CODE":"600519","SECURITY_NAME_ABBR":"贵州茅台","INDUSTRY_NAME":"白酒Ⅱ","REPORT_DATE":"2024-12-31 00:00:00","NOTICE_DATE":"2025-04-03 00:00:00","TOTAL_OPERATE_INCOME":174144000000.0,"PARENT_NETPROFIT":86228000000.0},
            {"SECURITY_CODE":"600519","SECURITY_NAME_ABBR":"贵州茅台","INDUSTRY_NAME":"白酒Ⅱ","REPORT_DATE":"2023-12-31 00:00:00","NOTICE_DATE":"2024-04-03 00:00:00","TOTAL_OPERATE_INCOME":150560000000.0,"PARENT_NETPROFIT":74734000000.0},
            {"SECURITY_CODE":"600519","SECURITY_NAME_ABBR":"贵州茅台","INDUSTRY_NAME":"白酒Ⅱ","REPORT_DATE":"2022-12-31 00:00:00","NOTICE_DATE":"2023-03-31 00:00:00","TOTAL_OPERATE_INCOME":127554000000.0,"PARENT_NETPROFIT":62716000000.0},
            {"SECURITY_CODE":"600519","SECURITY_NAME_ABBR":"贵州茅台","INDUSTRY_NAME":"白酒Ⅱ","REPORT_DATE":"2021-12-31 00:00:00","NOTICE_DATE":"2022-03-31 00:00:00","TOTAL_OPERATE_INCOME":109464000000.0,"PARENT_NETPROFIT":52460000000.0}
        ]}}"#;
        let cash = r#"{"success":true,"result":{"data":[
            {"REPORT_DATE":"2026-09-30 00:00:00","NOTICE_DATE":"2026-10-31 00:00:00","NETCASH_OPERATE":84058979832.29,"CONSTRUCT_LONG_ASSET":1449998414.96},
            {"REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-04-03 00:00:00","NETCASH_OPERATE":95000000000.0,"CONSTRUCT_LONG_ASSET":3200000000.0},
            {"REPORT_DATE":"2024-12-31 00:00:00","NOTICE_DATE":"2025-04-03 00:00:00","NETCASH_OPERATE":92464000000.0,"CONSTRUCT_LONG_ASSET":3500000000.0},
            {"REPORT_DATE":"2023-12-31 00:00:00","NOTICE_DATE":"2024-04-03 00:00:00","NETCASH_OPERATE":66593000000.0,"CONSTRUCT_LONG_ASSET":2800000000.0},
            {"REPORT_DATE":"2022-12-31 00:00:00","NOTICE_DATE":"2023-03-31 00:00:00","NETCASH_OPERATE":36699000000.0,"CONSTRUCT_LONG_ASSET":5200000000.0},
            {"REPORT_DATE":"2021-12-31 00:00:00","NOTICE_DATE":"2022-03-31 00:00:00","NETCASH_OPERATE":64029000000.0,"CONSTRUCT_LONG_ASSET":4000000000.0}
        ]}}"#;
        let bal = r#"{"success":true,"result":{"data":[
            {"REPORT_DATE":"2026-09-30 00:00:00","NOTICE_DATE":"2026-10-31 00:00:00","TOTAL_EQUITY":280421617022.85,"TOTAL_LIABILITIES":37883274859.87},
            {"REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-04-03 00:00:00","TOTAL_EQUITY":255000000000.0,"TOTAL_LIABILITIES":36000000000.0},
            {"REPORT_DATE":"2024-12-31 00:00:00","NOTICE_DATE":"2025-04-03 00:00:00","TOTAL_EQUITY":233100000000.0,"TOTAL_LIABILITIES":48000000000.0},
            {"REPORT_DATE":"2023-12-31 00:00:00","NOTICE_DATE":"2024-04-03 00:00:00","TOTAL_EQUITY":215600000000.0,"TOTAL_LIABILITIES":42000000000.0},
            {"REPORT_DATE":"2022-12-31 00:00:00","NOTICE_DATE":"2023-03-31 00:00:00","TOTAL_EQUITY":197400000000.0,"TOTAL_LIABILITIES":44000000000.0},
            {"REPORT_DATE":"2021-12-31 00:00:00","NOTICE_DATE":"2022-03-31 00:00:00","TOTAL_EQUITY":189500000000.0,"TOTAL_LIABILITIES":52000000000.0}
        ]}}"#;
        let main = r#"{"success":true,"result":{"data":[
            {"REPORT_DATE":"2026-09-30 00:00:00","NOTICE_DATE":"2026-10-31 00:00:00","REPORT_TYPE":"三季报","ROEJQ":24.47},
            {"REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-04-03 00:00:00","REPORT_TYPE":"年报","ROEJQ":36.50},
            {"REPORT_DATE":"2024-12-31 00:00:00","NOTICE_DATE":"2025-04-03 00:00:00","REPORT_TYPE":"年报","ROEJQ":36.02},
            {"REPORT_DATE":"2023-12-31 00:00:00","NOTICE_DATE":"2024-04-03 00:00:00","REPORT_TYPE":"年报","ROEJQ":34.19},
            {"REPORT_DATE":"2022-12-31 00:00:00","NOTICE_DATE":"2023-03-31 00:00:00","REPORT_TYPE":"年报","ROEJQ":30.26},
            {"REPORT_DATE":"2021-12-31 00:00:00","NOTICE_DATE":"2022-03-31 00:00:00","REPORT_TYPE":"年报","ROEJQ":29.90}
        ]}}"#;
        let bonus = r#"{"success":true,"result":{"data":[
            {"REPORT_DATE":"2026-09-30 00:00:00","PRETAX_BONUS_RMB":256.0,"IMPL_PLAN_PROFILE":"10派256.00元","TOTAL_SHARES":1250081601},
            {"REPORT_DATE":"2025-12-31 00:00:00","PRETAX_BONUS_RMB":276.24,"IMPL_PLAN_PROFILE":"10派276.24元","TOTAL_SHARES":1256197800},
            {"REPORT_DATE":"2024-12-31 00:00:00","PRETAX_BONUS_RMB":276.24,"IMPL_PLAN_PROFILE":"10派276.24元","TOTAL_SHARES":1256197800},
            {"REPORT_DATE":"2023-12-31 00:00:00","PRETAX_BONUS_RMB":308.76,"IMPL_PLAN_PROFILE":"10派308.76元","TOTAL_SHARES":1256197800},
            {"REPORT_DATE":"2022-12-31 00:00:00","PRETAX_BONUS_RMB":259.11,"IMPL_PLAN_PROFILE":"10派259.11元","TOTAL_SHARES":1256197800}
        ]}}"#;
        parse_eastmoney_financial_bundle("600519", "SH", 5, income, cash, bal, main, Some(bonus), None)
            .expect("600519 解析应成功")
    }

    #[test]
    fn consumer_stock_600519_builds_multi_year_series_with_disclosed_at_and_oe() {
        let series = fixture_600519_series();
        assert_eq!(series.code, "600519");
        assert_eq!(series.name, "贵州茅台");
        assert_eq!(series.is_financial_sector, Some(false));
        // 5 年年报 + 最新 2026 三季报 = 6 期
        assert_eq!(series.reports.len(), 6);
        assert!(series.reports.iter().all(|r| !r.disclosed_at.is_empty()));
        assert_eq!(series.reports.last().unwrap().report_version, "q3");
        assert!(series
            .reports
            .iter()
            .filter(|r| r.period.ends_with("-12-31"))
            .all(|r| r.report_version == "annual"));
        let multi = compute_multi_period_quality(&series, "2026-12-12", false);
        assert!(!multi.is_financial_sector);
        assert!(multi.oe_proxy_latest.is_some());
        assert!(multi.cum_oe_ratio.is_some());
        assert!((multi.roe_median.unwrap() - 34.19).abs() < 1e-6, "ROEJQ 应以百分点数保存与计算: {:?}", multi.roe_median);
        assert_eq!(multi.consecutive_roe_ge_15, 5);
    }

    #[test]
    fn parse_eastmoney_bundle_rejects_corrupt_or_failed_core_tables() {
        let ok = r#"{"success":true,"result":{"data":[{"REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-04-01 00:00:00","TOTAL_OPERATE_INCOME":100.0,"PARENT_NETPROFIT":20.0}]}}"#;
        let fail_biz = r#"{"success":false,"message":"rate limited"}"#;
        let bad_json = "<html>502 Bad Gateway</html>";
        let bad_shape = r#"{"success":true,"result":{"data":"not-an-array"}}"#;
        for (label, cash, bal, main) in [
            ("cashflow success:false", fail_biz, ok, ok),
            ("balance corrupt json", ok, bad_json, ok),
            ("main non-array data", ok, ok, bad_shape),
        ] {
            let err = parse_eastmoney_financial_bundle("600519", "SH", 5, ok, cash, bal, main, None, None)
                .expect_err(label);
            assert!(!err.to_string().is_empty(), "{label}");
        }
    }

    #[test]
    fn bank_stock_600036_marks_financial_sector_exempt() {
        let income = r#"{"success":true,"result":{"data":[
            {"SECURITY_CODE":"600036","SECURITY_NAME_ABBR":"招商银行","INDUSTRY_NAME":"银行Ⅱ","REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-03-28 00:00:00","TOTAL_OPERATE_INCOME":337000000000.0,"PARENT_NETPROFIT":148000000000.0},
            {"SECURITY_CODE":"600036","SECURITY_NAME_ABBR":"招商银行","INDUSTRY_NAME":"银行Ⅱ","REPORT_DATE":"2024-12-31 00:00:00","NOTICE_DATE":"2025-03-26 00:00:00","TOTAL_OPERATE_INCOME":337500000000.0,"PARENT_NETPROFIT":148300000000.0},
            {"SECURITY_CODE":"600036","SECURITY_NAME_ABBR":"招商银行","INDUSTRY_NAME":"银行Ⅱ","REPORT_DATE":"2023-12-31 00:00:00","NOTICE_DATE":"2024-03-26 00:00:00","TOTAL_OPERATE_INCOME":339100000000.0,"PARENT_NETPROFIT":146600000000.0}
        ]}}"#;
        let cash = r#"{"success":true,"result":{"data":[]}}"#;
        let bal = r#"{"success":true,"result":{"data":[
            {"REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-03-28 00:00:00","TOTAL_EQUITY":1300000000000.0,"TOTAL_LIABILITIES":11500000000000.0},
            {"REPORT_DATE":"2024-12-31 00:00:00","NOTICE_DATE":"2025-03-26 00:00:00","TOTAL_EQUITY":1200000000000.0,"TOTAL_LIABILITIES":10800000000000.0},
            {"REPORT_DATE":"2023-12-31 00:00:00","NOTICE_DATE":"2024-03-26 00:00:00","TOTAL_EQUITY":1080000000000.0,"TOTAL_LIABILITIES":9900000000000.0}
        ]}}"#;
        let main = r#"{"success":true,"result":{"data":[
            {"REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-03-28 00:00:00","ORG_TYPE":"银行","ROEJQ":13.2},
            {"REPORT_DATE":"2024-12-31 00:00:00","NOTICE_DATE":"2025-03-26 00:00:00","ORG_TYPE":"银行","ROEJQ":14.5},
            {"REPORT_DATE":"2023-12-31 00:00:00","NOTICE_DATE":"2024-03-26 00:00:00","ORG_TYPE":"银行","ROEJQ":16.2}
        ]}}"#;
        let series = parse_eastmoney_financial_bundle("600036", "SH", 5, income, cash, bal, main, None, None)
            .expect("600036 解析应成功");
        assert_eq!(series.is_financial_sector, Some(true));
        assert!(series.reports.len() >= 3);

        let multi = compute_multi_period_quality(&series, "2026-12-12", false);
        assert!(multi.is_financial_sector);
        assert_eq!(
            multi.metric_reasons.get("oe_proxy").map(String::as_str),
            Some("FINANCIAL_SECTOR_EXEMPT")
        );
        assert_eq!(
            multi.metric_reasons.get("cum_oe_ratio").map(String::as_str),
            Some("FINANCIAL_SECTOR_EXEMPT")
        );

        let snap = build_stock_series_snapshot(&series, "2026-12-12", false, None).unwrap();
        let oe_item = snap.items.iter().find(|it| it.id == "fin:oe_proxy").unwrap();
        assert_eq!(oe_item.status, "not_applicable");
        assert_eq!(oe_item.reason, "FINANCIAL_SECTOR_EXEMPT");
    }

    #[test]
    fn offline_all_sources_failed_falls_back_to_sqlite_with_stale_flag() {
        use std::path::PathBuf;
        // 与 db.rs 测试一致落在工程 target/test-tmp，避免系统临时目录在沙箱/杀软下不可写。
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("fin-fallback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let series = fixture_600519_series();
        {
            let mut db = ShisuiDb::open_at(&dir).expect("open temp db");
            let inserted = db
                .upsert_stock_financials(&series.reports, "eastmoney_f10")
                .expect("seed stock financials");
            assert_eq!(inserted, 6);
        }

        let router = SourceRouter::new();
        let res = fetch_stock_financials_with_fetcher(&dir, "600519", &router, |_src| {
            Err("network timeout".to_string())
        })
        .expect("all-online-failed should fall back to local sqlite");

        assert!(res.stale);
        assert_eq!(res.source, "sqlite_local");
        assert!(res
            .degraded_note
            .as_deref()
            .unwrap_or("")
            .contains("在线源暂不可用"));
        assert_eq!(res.series.reports.len(), 6);

        {
            let db = ShisuiDb::open_at(&dir).unwrap();
            let wm = db
                .get_watermark(DatasetId::StockFinancials.as_str(), "600519")
                .unwrap()
                .expect("sync failure watermark should be recorded");
            assert!(wm.consecutive_failures >= 1);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn db_fallback_filters_future_disclosed_and_uses_visible_latest_report() {
        use std::path::PathBuf;
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("fin-pit-future-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut series = fixture_600519_series();
        let latest = series
            .reports
            .iter_mut()
            .find(|r| r.period == "2026-09-30")
            .expect("fixture 最新三季报");
        latest.disclosed_at = "2099-01-01".into();
        {
            let mut db = ShisuiDb::open_at(&dir).expect("open temp db");
            db.upsert_stock_financials(&series.reports, "eastmoney_f10")
                .expect("seed stock financials");
        }

        let router = SourceRouter::new();
        let res = fetch_stock_financials_with_fetcher(&dir, "600519", &router, |_src| {
            Err("network timeout".to_string())
        })
        .expect("DB fallback should succeed with visible reports");
        assert!(res.stale);
        assert_eq!(res.series.reports.len(), 5, "未来披露的 2026Q3 必须被过滤");
        assert!(!res
            .series
            .reports
            .iter()
            .any(|r| r.disclosed_at == "2099-01-01"));
        assert_eq!(
            res.latest_report.as_ref().map(|r| r.period.as_str()),
            Some("2025-12-31"),
            "latest_report 不得取自未过滤的 reports.last()"
        );

        // 固定 eval_date 的内部入口让过滤边界可重复验证。
        let router_fixed = SourceRouter::new();
        let fixed = fetch_stock_financials_with_fetcher_eval(
            &dir,
            "600519",
            &router_fixed,
            "2026-12-16",
            |_src| Err("network timeout".to_string()),
        )
        .expect("fixed eval date fallback");
        assert_eq!(fixed.series.reports.len(), 5);
        assert_eq!(
            fixed.latest_report.as_ref().map(|r| r.period.as_str()),
            Some("2025-12-31")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_financial_tables_are_rejected_before_parsing_or_persisting() {
        let ok = || -> Result<String, anyhow::Error> { Ok("{}".to_string()) };
        let err = || -> Result<String, anyhow::Error> { Err(anyhow!("HTTP 502")) };
        let cases = [
            ("利润表", require_complete_statements(err(), ok(), ok(), ok())),
            ("现金流表", require_complete_statements(ok(), err(), ok(), ok())),
            ("资产负债表", require_complete_statements(ok(), ok(), err(), ok())),
            ("主要指标", require_complete_statements(ok(), ok(), ok(), err())),
        ];
        for (label, res) in cases {
            let msg = res.expect_err("任一核心表失败都不得视为完整抓取");
            assert!(msg.contains(label), "{label}: {msg}");
            assert!(msg.contains("不完整") && msg.contains("不落库"), "{label}: {msg}");
        }
        assert!(require_complete_statements(ok(), ok(), ok(), ok()).is_ok());
    }

    #[test]
    fn historical_reports_do_not_backfill_live_total_shares_and_parse_total_assets() {
        let income = r#"{"success":true,"result":{"data":[
            {"SECURITY_CODE":"600519","SECURITY_NAME_ABBR":"贵州茅台","INDUSTRY_NAME":"白酒Ⅱ","REPORT_DATE":"2024-12-31 00:00:00","NOTICE_DATE":"2025-04-03 00:00:00","TOTAL_OPERATE_INCOME":174144000000.0,"PARENT_NETPROFIT":86228000000.0},
            {"SECURITY_CODE":"600519","SECURITY_NAME_ABBR":"贵州茅台","INDUSTRY_NAME":"白酒Ⅱ","REPORT_DATE":"2023-12-31 00:00:00","NOTICE_DATE":"2024-04-03 00:00:00","TOTAL_OPERATE_INCOME":150560000000.0,"PARENT_NETPROFIT":74734000000.0}
        ]}}"#;
        let cash = r#"{"success":true,"result":{"data":[]}}"#;
        let bal = r#"{"success":true,"result":{"data":[
            {"REPORT_DATE":"2024-12-31 00:00:00","NOTICE_DATE":"2025-04-03 00:00:00","TOTAL_ASSETS":281100000000.0,"TOTAL_EQUITY":233100000000.0,"TOTAL_LIABILITIES":48000000000.0},
            {"REPORT_DATE":"2023-12-31 00:00:00","NOTICE_DATE":"2024-04-03 00:00:00","TOTAL_ASSETS":257600000000.0,"TOTAL_EQUITY":215600000000.0,"TOTAL_LIABILITIES":42000000000.0,"SHARE_CAPITAL":1256197800.0}
        ]}}"#;
        let main = r#"{"success":true,"result":{"data":[]}}"#;
        let live_meta = parse_stock_quote_meta(
            r#"{"data":{"f58":"贵州茅台","f127":"白酒Ⅱ","f84":9999999999}}"#,
        );
        let series = parse_eastmoney_financial_bundle(
            "600519",
            "SH",
            5,
            income,
            cash,
            bal,
            main,
            None,
            Some(live_meta),
        )
        .expect("解析应成功");
        let r2024 = series.reports.iter().find(|r| r.period == "2024-12-31").unwrap();
        let r2023 = series.reports.iter().find(|r| r.period == "2023-12-31").unwrap();
        assert_eq!(r2024.total_shares, None, "历史报告缺失 SHARE_CAPITAL 时不得用实时股本回填");
        assert!(!r2024.fields.contains_key("total_shares"));
        assert_eq!(r2024.dividend_cash, None);
        assert_eq!(
            r2024.fields.get("total_assets").and_then(|v| v.value),
            Some(281_100_000_000.0)
        );
        assert_eq!(r2023.total_shares, Some(1_256_197_800.0));
        assert_eq!(
            r2023.fields.get("total_assets").and_then(|v| v.value),
            Some(257_600_000_000.0)
        );
    }

    #[test]
    fn bonus_failure_preserves_existing_dividend_per_share_in_sqlite() {
        use std::path::PathBuf;
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("fin-bonus-preserve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let seeded = fixture_600519_series();
        let old_dps = seeded
            .reports
            .iter()
            .find(|r| r.period == "2025-12-31")
            .and_then(|r| r.fields.get("dividend_per_share"))
            .and_then(|v| v.value)
            .expect("fixture 2025 dividend_per_share");
        {
            let mut db = ShisuiDb::open_at(&dir).expect("open temp db");
            db.upsert_stock_financials(&seeded.reports, "eastmoney_f10")
                .expect("seed stock financials");
        }

        // 模拟分红表抓取失败：新报告不含 dividend_per_share，且 bonus_available = false。
        let mut updated = seeded.clone();
        for r in &mut updated.reports {
            r.fields.remove("dividend_per_share");
            r.dividend_cash = None;
        }
        let router = SourceRouter::new();
        let _res = fetch_stock_financials_with_bundle_fetcher_eval(
            &dir,
            "600519",
            &router,
            "2026-12-16",
            |src| {
                if src == "eastmoney_f10" {
                    Ok((updated.clone(), false))
                } else {
                    Err("unused".to_string())
                }
            },
        )
        .expect("refresh without bonus table should succeed");

        let db = ShisuiDb::open_at(&dir).expect("reopen temp db");
        let persisted = db.query_stock_financials("600519", None).expect("query persisted");
        let r2025 = persisted.reports.iter().find(|r| r.period == "2025-12-31").unwrap();
        let kept_dps = r2025
            .fields
            .get("dividend_per_share")
            .and_then(|v| v.value);
        assert_eq!(kept_dps, Some(old_dps), "分红表失败时必须保留 SQLite 原有每股分红");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn org_type_bank_sets_financial_exemption_even_when_quote_industry_is_generic() {
        let income = r#"{"success":true,"result":{"data":[
            {"SECURITY_CODE":"600036","SECURITY_NAME_ABBR":"招商银行","REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-03-28 00:00:00","TOTAL_OPERATE_INCOME":337000000000.0,"PARENT_NETPROFIT":148000000000.0}
        ]}}"#;
        let cash = r#"{"success":true,"result":{"data":[]}}"#;
        let bal = r#"{"success":true,"result":{"data":[
            {"REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-03-28 00:00:00","TOTAL_EQUITY":1300000000000.0,"TOTAL_LIABILITIES":11500000000000.0}
        ]}}"#;
        let main = r#"{"success":true,"result":{"data":[
            {"REPORT_DATE":"2025-12-31 00:00:00","NOTICE_DATE":"2026-03-28 00:00:00","ORG_TYPE":"银行","ROEJQ":13.2}
        ]}}"#;
        let meta = StockMeta {
            company: Some("招商银行".into()),
            industry: Some("金融服务".into()),
        };
        let series = parse_eastmoney_financial_bundle("600036", "SH", 5, income, cash, bal, main, None, Some(meta))
            .expect("解析应成功");
        assert_eq!(series.reports[0].is_financial_sector, Some(true));
    }
}
