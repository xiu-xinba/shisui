//! 1.7.0 海外域（只读最小版）：标普500 + 纳指100 + U.S. Treasury 官方 par/real yield + USD/CNY + QDII 同日同币种折溢价。
//!
//! 硬边界（对应 `docs/PLAN.md` §7.4 / §7.8 与 `docs/rules/overseas-domain-1.7.0.md`）：
//! - **独立资产域**：绝不复用 A 股 PE / 股息 / 股债差，绝不混入 A 股罗盘；
//! - **官方美债优先**：只取 U.S. Treasury 官方每日 par yield（10Y/2Y/2s10s）与官方 real yield（10Y TIPS），
//!   绝不用商业聚合器替代官方基准；
//! - **估值许可闸门**：S&P 500 与 Nasdaq-100 官方指数估值未获许可前，估值字段严格保持 `missing`
//!   （`OVERSEAS_INDEX_VALUATION_UNLICENSED`），绝不用第三方估值冒充；
//! - **重叠风险显式披露**：标普500 与纳指100 成分高度重叠，输出 `overlap_warning`，不合并评分；
//! - **双时区与同日同币种 QDII 折溢价**：显式区分 `America/New_York` 与 `Asia/Shanghai`，
//!   QDII 折溢价仅在同日同币种（`CNY`）下计算，滞后标 `stale` (`NAV_LAGS_CLOSE`)，绝不跨日错配；
//! - **无交易指令**：只输出事实、口径与缺口，不含买卖指令、目标价、仓位比例或收益承诺。

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::core::data::{self, IndexPoint};
use crate::core::etf_metrics;
use crate::core::source_registry::DatasetId;
use crate::core::us_calendar::{self, UsMarketClock};
use crate::core::valuation::Status;

pub const OVERSEAS_SCHEMA: &str = "shisui-overseas/1";
pub const US_TIMEZONE: &str = "America/New_York";
pub const CN_TIMEZONE: &str = "Asia/Shanghai";

pub const R_OVERSEAS_VALUATION_UNLICENSED: &str = "OVERSEAS_INDEX_VALUATION_UNLICENSED";
pub const R_TREASURY_UNAVAILABLE: &str = "US_TREASURY_UNAVAILABLE";
pub const R_TREASURY_STALE: &str = "US_TREASURY_STALE";
pub const R_FX_UNAVAILABLE: &str = "FX_USD_CNY_UNAVAILABLE";
pub const R_INDEX_UNAVAILABLE: &str = "OVERSEAS_INDEX_UNAVAILABLE";
pub const R_INDEX_STALE: &str = "OVERSEAS_INDEX_STALE";
pub const R_MA200_INSUFFICIENT: &str = "MA200_SAMPLE_INSUFFICIENT";

pub const OVERLAP_WARNING: &str = "标普500 与纳斯达克100 头部大盘科技成分高度重叠；两者不合并评分，请勿把两只 QDII 持仓直接相加视作充分分散。";

#[derive(Clone, Copy)]
pub struct QdiiSpec {
    pub fund_code: &'static str,
    pub fund_name: &'static str,
    pub tracks_index: &'static str,
    pub tracks_name: &'static str,
}

pub const QDII_SPECS: &[QdiiSpec] = &[
    QdiiSpec {
        fund_code: "513500",
        fund_name: "标普500ETF博时",
        tracks_index: "SPX",
        tracks_name: "标普500",
    },
    QdiiSpec {
        fund_code: "513100",
        fund_name: "纳指ETF国泰",
        tracks_index: "NDX100",
        tracks_name: "纳斯达克100",
    },
    QdiiSpec {
        fund_code: "159941",
        fund_name: "纳指ETF广发",
        tracks_index: "NDX100",
        tracks_name: "纳斯达克100",
    },
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreasuryParRow {
    pub date: String,
    pub y2_pct: Option<f64>,
    pub y10_pct: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreasuryRealRow {
    pub date: String,
    pub tips10_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UsTreasuryView {
    pub status: Status,
    pub as_of: Option<String>,
    pub timezone: String,
    pub source: String,
    pub license_note: String,
    pub y10_pct: Option<f64>,
    pub y2_pct: Option<f64>,
    pub spread_2s10s_pp: Option<f64>,
    pub tips10_pct: Option<f64>,
    pub tips_as_of: Option<String>,
    pub breakeven10_pct: Option<f64>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FxUsdCnyView {
    pub status: Status,
    pub pair: String,
    pub rate: Option<f64>,
    pub as_of: Option<String>,
    pub published_at: Option<String>,
    pub timezone: String,
    pub source: String,
    /// `central_parity`（CFETS 官方中间价）或 `offshore_spot_fallback`（USDCNH 离岸参考，不冒充中间价）。
    pub kind: String,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OverseasIndexView {
    pub code: String,
    pub name: String,
    pub secid: String,
    pub timezone: String,
    pub status: Status,
    pub trade_date: Option<String>,
    pub close: Option<f64>,
    pub change_1d_pct: Option<f64>,
    pub return_20d_pct: Option<f64>,
    pub ma200: Option<f64>,
    pub ma200_position: Option<String>,
    pub ma200_status: Status,
    pub samples: usize,
    pub source: String,
    /// 海外指数官方估值未获许可前恒为 `missing`（不找第三方冒充）。
    pub valuation_status: Status,
    pub valuation_reason: String,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QdiiEtfView {
    pub fund_code: String,
    pub fund_name: String,
    pub tracks_index: String,
    pub tracks_name: String,
    pub currency: String,
    pub timezone: String,
    pub close: Option<f64>,
    pub close_date: Option<String>,
    pub unit_nav: Option<f64>,
    pub nav_date: Option<String>,
    pub premium_as_of: Option<String>,
    pub premium_pct: Option<f64>,
    pub premium_status: Status,
    pub premium_reason: Option<String>,
    pub avg_amount_20d_yi: Option<f64>,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OverseasResearchSnapshot {
    pub schema: String,
    pub generated_at: String,
    pub us_timezone: String,
    pub cn_timezone: String,
    pub us_calendar: UsMarketClock,
    pub treasury: UsTreasuryView,
    pub fx: FxUsdCnyView,
    pub indices: Vec<OverseasIndexView>,
    pub qdii_etfs: Vec<QdiiEtfView>,
    pub overlap_warning: String,
    pub gaps: Vec<String>,
    pub notes: Vec<String>,
}

// ---------- 纯解析函数（零网络，单测覆盖） ----------

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

fn parse_us_date(raw: &str) -> Option<String> {
    let s = raw.trim().trim_matches('"');
    if let Ok(d) = NaiveDate::parse_from_str(s, "%m/%d/%Y") {
        return Some(d.format("%Y-%m-%d").to_string());
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(d.format("%Y-%m-%d").to_string());
    }
    None
}

fn parse_rate_cell(raw: Option<&String>) -> Option<f64> {
    let s = raw?.trim().trim_matches('"');
    if s.is_empty() || s.eq_ignore_ascii_case("n/a") {
        return None;
    }
    let v = s.parse::<f64>().ok()?;
    (v.is_finite() && (-5.0..=30.0).contains(&v)).then_some(v)
}

/// 解析 U.S. Treasury 官方 `daily_treasury_yield_curve` CSV（按日期升序返回）。
pub fn parse_treasury_par_yield_csv(text: &str) -> Result<Vec<TreasuryParRow>, String> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| "US_TREASURY_CSV_EMPTY".to_string())?;
    let headers: Vec<String> = parse_csv_line(header_line.trim_start_matches('\u{feff}'))
        .into_iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let date_idx = headers
        .iter()
        .position(|h| h == "date")
        .ok_or_else(|| "US_TREASURY_MISSING_DATE_COLUMN".to_string())?;
    let y2_idx = headers.iter().position(|h| h == "2 yr");
    let y10_idx = headers
        .iter()
        .position(|h| h == "10 yr")
        .ok_or_else(|| "US_TREASURY_MISSING_10YR_COLUMN".to_string())?;

    let mut by_date: BTreeMap<String, TreasuryParRow> = BTreeMap::new();
    for line in lines {
        let cells = parse_csv_line(line);
        let Some(date) = cells.get(date_idx).and_then(|s| parse_us_date(s)) else {
            continue;
        };
        let y2 = y2_idx.and_then(|i| parse_rate_cell(cells.get(i)));
        let y10 = parse_rate_cell(cells.get(y10_idx));
        if y2.is_some() || y10.is_some() {
            by_date.insert(
                date.clone(),
                TreasuryParRow {
                    date,
                    y2_pct: y2,
                    y10_pct: y10,
                },
            );
        }
    }
    if by_date.is_empty() {
        return Err("US_TREASURY_PAR_NO_ROWS".to_string());
    }
    Ok(by_date.into_values().collect())
}

/// 解析 U.S. Treasury 官方 `daily_treasury_real_yield_curve` CSV（10Y TIPS 实际收益率，升序）。
pub fn parse_treasury_real_yield_csv(text: &str) -> Result<Vec<TreasuryRealRow>, String> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| "US_TREASURY_REAL_CSV_EMPTY".to_string())?;
    let headers: Vec<String> = parse_csv_line(header_line.trim_start_matches('\u{feff}'))
        .into_iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let date_idx = headers
        .iter()
        .position(|h| h == "date")
        .ok_or_else(|| "US_TREASURY_REAL_MISSING_DATE_COLUMN".to_string())?;
    let y10_idx = headers
        .iter()
        .position(|h| h == "10 yr")
        .ok_or_else(|| "US_TREASURY_REAL_MISSING_10YR_COLUMN".to_string())?;

    let mut by_date: BTreeMap<String, TreasuryRealRow> = BTreeMap::new();
    for line in lines {
        let cells = parse_csv_line(line);
        let Some(date) = cells.get(date_idx).and_then(|s| parse_us_date(s)) else {
            continue;
        };
        if let Some(tips10) = parse_rate_cell(cells.get(y10_idx)) {
            by_date.insert(
                date.clone(),
                TreasuryRealRow {
                    date,
                    tips10_pct: Some(tips10),
                },
            );
        }
    }
    if by_date.is_empty() {
        return Err("US_TREASURY_REAL_NO_ROWS".to_string());
    }
    Ok(by_date.into_values().collect())
}

/// 解析中国外汇交易中心 CFETS `ccpr.json` 中的 USD/CNY 人民币汇率中间价。
pub fn parse_cfets_usd_cny(text: &str) -> Result<FxUsdCnyView, String> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("CFETS_JSON_INVALID：{e}"))?;
    let last_date_raw = v
        .pointer("/data/lastDate")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim();
    let as_of = data::normalize_date(last_date_raw);
    if as_of.len() != 10 {
        return Err("CFETS_MISSING_DATE".to_string());
    }
    let records = v
        .get("records")
        .and_then(|x| x.as_array())
        .ok_or_else(|| "CFETS_MISSING_RECORDS".to_string())?;
    let usd = records
        .iter()
        .find(|r| {
            r.get("vrtEName").and_then(|x| x.as_str()) == Some("USD/CNY")
                || r.get("vrtName").and_then(|x| x.as_str()) == Some("美元/人民币")
        })
        .ok_or_else(|| "CFETS_MISSING_USD_CNY".to_string())?;
    let rate = usd
        .get("price")
        .and_then(|x| {
            x.as_f64()
                .or_else(|| x.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        })
        .filter(|r| r.is_finite() && *r > 1.0 && *r < 30.0)
        .ok_or_else(|| "CFETS_INVALID_RATE".to_string())?;

    Ok(FxUsdCnyView {
        status: Status::Available,
        pair: "USD/CNY".to_string(),
        rate: Some(rate),
        as_of: Some(as_of),
        published_at: (!last_date_raw.is_empty()).then(|| last_date_raw.to_string()),
        timezone: CN_TIMEZONE.to_string(),
        source: "cfets_official".to_string(),
        kind: "central_parity".to_string(),
        reason: None,
    })
}

/// 组装美债官方曲线视图（2s10s 与 10Y breakeven 仅在同日双值有效时派生）。
pub fn build_treasury_view(
    par_rows: &[TreasuryParRow],
    real_rows: &[TreasuryRealRow],
) -> UsTreasuryView {
    let Some(latest_par) = par_rows.last() else {
        return UsTreasuryView {
            status: Status::Missing,
            as_of: None,
            timezone: US_TIMEZONE.to_string(),
            source: "us_treasury_official".to_string(),
            license_note: "U.S. Department of the Treasury 官方公开收益率曲线（公有领域）".to_string(),
            y10_pct: None,
            y2_pct: None,
            spread_2s10s_pp: None,
            tips10_pct: None,
            tips_as_of: None,
            breakeven10_pct: None,
            reason: Some(R_TREASURY_UNAVAILABLE.to_string()),
        };
    };
    let round4 = |v: f64| (v * 10_000.0).round() / 10_000.0;
    let spread_2s10s_pp = match (latest_par.y10_pct, latest_par.y2_pct) {
        (Some(y10), Some(y2)) => Some(round4(y10 - y2)),
        _ => None,
    };
    let latest_real = real_rows.last();
    let tips10_pct = latest_real.and_then(|r| r.tips10_pct);
    let tips_as_of = latest_real.map(|r| r.date.clone());
    // 10Y breakeven 仅在名义 10Y 与 10Y TIPS 同日有效时派生，严禁跨日相减。
    let breakeven10_pct = match (latest_par.y10_pct, latest_real) {
        (Some(y10), Some(r)) if r.date == latest_par.date => r.tips10_pct.map(|t| round4(y10 - t)),
        _ => None,
    };
    UsTreasuryView {
        status: Status::Available,
        as_of: Some(latest_par.date.clone()),
        timezone: US_TIMEZONE.to_string(),
        source: "us_treasury_official".to_string(),
        license_note: "U.S. Department of the Treasury 官方公开收益率曲线（公有领域）".to_string(),
        y10_pct: latest_par.y10_pct,
        y2_pct: latest_par.y2_pct,
        spread_2s10s_pp,
        tips10_pct,
        tips_as_of,
        breakeven10_pct,
        reason: None,
    }
}

/// 组装美股指数水平与 MA200 趋势视图（估值严格标 `missing` / `OVERSEAS_INDEX_VALUATION_UNLICENSED`）。
pub fn build_overseas_index_view(
    code: &str,
    name: &str,
    secid: &str,
    points: &[IndexPoint],
    fetch_error: Option<&str>,
) -> OverseasIndexView {
    let mut clean: Vec<(&str, f64)> = points
        .iter()
        .filter(|p| p.date.len() == 10 && p.close.is_finite() && p.close > 0.0)
        .map(|p| (p.date.as_str(), p.close))
        .collect();
    clean.sort_by_key(|(d, _)| *d);
    clean.dedup_by(|a, b| a.0 == b.0);

    let Some(&(trade_date, close)) = clean.last() else {
        return OverseasIndexView {
            code: code.to_string(),
            name: name.to_string(),
            secid: secid.to_string(),
            timezone: US_TIMEZONE.to_string(),
            status: Status::Missing,
            trade_date: None,
            close: None,
            change_1d_pct: None,
            return_20d_pct: None,
            ma200: None,
            ma200_position: None,
            ma200_status: Status::Missing,
            samples: 0,
            source: "eastmoney_overseas".to_string(),
            valuation_status: Status::Missing,
            valuation_reason: R_OVERSEAS_VALUATION_UNLICENSED.to_string(),
            reason: Some(
                fetch_error
                    .map(|e| format!("{R_INDEX_UNAVAILABLE}：{e}"))
                    .unwrap_or_else(|| R_INDEX_UNAVAILABLE.to_string()),
            ),
        };
    };

    let n = clean.len();
    let change_1d_pct = (n >= 2).then(|| (close / clean[n - 2].1 - 1.0) * 100.0);
    let return_20d_pct = (n >= 21).then(|| (close / clean[n - 21].1 - 1.0) * 100.0);
    let (ma200, ma200_position, ma200_status) = if n >= 200 {
        let sum: f64 = clean[n - 200..].iter().map(|(_, c)| *c).sum();
        let avg = sum / 200.0;
        let pos = if (close - avg).abs() <= 1e-9 {
            "at"
        } else if close > avg {
            "above"
        } else {
            "below"
        };
        (Some(avg), Some(pos.to_string()), Status::Available)
    } else {
        (None, None, Status::InsufficientSample)
    };

    OverseasIndexView {
        code: code.to_string(),
        name: name.to_string(),
        secid: secid.to_string(),
        timezone: US_TIMEZONE.to_string(),
        status: Status::Available,
        trade_date: Some(trade_date.to_string()),
        close: Some(close),
        change_1d_pct,
        return_20d_pct,
        ma200,
        ma200_position,
        ma200_status,
        samples: n,
        source: "eastmoney_overseas".to_string(),
        valuation_status: Status::Missing,
        valuation_reason: R_OVERSEAS_VALUATION_UNLICENSED.to_string(),
        reason: (ma200_status != Status::Available).then(|| R_MA200_INSUFFICIENT.to_string()),
    }
}

/// 组装单只 QDII ETF 同日同币种（CNY）折溢价视图，复用 `etf_metrics::premium_assess` 严防跨日错配。
pub fn build_qdii_etf_view(
    spec: QdiiSpec,
    daily_points: &[IndexPoint],
    nav_rows: &[etf_metrics::NavRow],
    eval_date_cst: NaiveDate,
) -> QdiiEtfView {
    let mut closes: Vec<(NaiveDate, f64)> = daily_points
        .iter()
        .filter_map(|p| {
            let d = NaiveDate::parse_from_str(&data::normalize_date(&p.date), "%Y-%m-%d").ok()?;
            (p.close.is_finite() && p.close > 0.0).then_some((d, p.close))
        })
        .collect();
    closes.sort_by_key(|(d, _)| *d);
    closes.dedup_by(|a, b| a.0 == b.0);

    let amounts: Vec<f64> = daily_points
        .iter()
        .filter_map(|p| p.amount_yi.filter(|a| a.is_finite() && *a >= 0.0))
        .collect();
    let avg_amount_20d_yi = if amounts.len() >= 20 {
        let slice = &amounts[amounts.len() - 20..];
        Some(slice.iter().sum::<f64>() / slice.len() as f64)
    } else {
        None
    };

    let assess = etf_metrics::premium_assess(&closes, nav_rows, eval_date_cst);
    let latest_close = closes.last().copied();
    let latest_nav = nav_rows.last().copied();

    QdiiEtfView {
        fund_code: spec.fund_code.to_string(),
        fund_name: spec.fund_name.to_string(),
        tracks_index: spec.tracks_index.to_string(),
        tracks_name: spec.tracks_name.to_string(),
        currency: "CNY".to_string(),
        timezone: CN_TIMEZONE.to_string(),
        close: latest_close.map(|(_, c)| c).or(assess.close),
        close_date: latest_close
            .map(|(d, _)| d.format("%Y-%m-%d").to_string())
            .or_else(|| assess.as_of.clone()),
        unit_nav: latest_nav.map(|(_, n, _)| n).or(assess.nav),
        nav_date: latest_nav
            .map(|(d, _, _)| d.format("%Y-%m-%d").to_string())
            .or_else(|| assess.as_of.clone()),
        premium_as_of: assess.as_of,
        premium_pct: assess.value.map(|v| v * 100.0),
        premium_status: assess.status,
        premium_reason: (!assess.reason.is_empty() && assess.reason != "OK").then_some(assess.reason),
        avg_amount_20d_yi,
        source: "eastmoney_qdii_cny".to_string(),
    }
}

pub fn assemble_overseas_snapshot(
    treasury: UsTreasuryView,
    fx: FxUsdCnyView,
    indices: Vec<OverseasIndexView>,
    qdii_etfs: Vec<QdiiEtfView>,
) -> OverseasResearchSnapshot {
    let clock = us_calendar::us_market_clock(chrono::Utc::now());
    assemble_overseas_snapshot_at(clock, treasury, fx, indices, qdii_etfs)
}

pub fn assemble_overseas_snapshot_at(
    us_calendar: UsMarketClock,
    mut treasury: UsTreasuryView,
    fx: FxUsdCnyView,
    mut indices: Vec<OverseasIndexView>,
    qdii_etfs: Vec<QdiiEtfView>,
) -> OverseasResearchSnapshot {
    if let Ok(target) = NaiveDate::parse_from_str(&us_calendar.target_trade_date, "%Y-%m-%d") {
        // 美债收益率常在美东 18:00 后更新且受 SIFMA 债市假日影响（如哥伦布日/退伍军人节），
        // 允许 2 个 NYSE 交易日宽限；滞后 ≥3 个 NYSE 交易日时诚实降级为 stale。
        if treasury.status == Status::Available {
            if let Some(d) = treasury
                .as_of
                .as_deref()
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            {
                let lag = us_calendar::nyse_trading_days_between(d, target);
                if lag >= 3 {
                    treasury.status = Status::Stale;
                    treasury.reason = Some(format!("{R_TREASURY_STALE}:lag={lag}d"));
                }
            }
        }
        // 美股核心指数相对目标美东交易日滞后 ≥2 个 NYSE 交易日时诚实标 stale，
        // 避免把旧缓存或断更行情冒充当日有效收盘；周末与 NYSE 法定节假日不误报滞后。
        for idx in &mut indices {
            if idx.status == Status::Available {
                if let Some(d) = idx
                    .trade_date
                    .as_deref()
                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
                {
                    let lag = us_calendar::nyse_trading_days_between(d, target);
                    if lag >= 2 {
                        idx.status = Status::Stale;
                        idx.reason = Some(format!("{R_INDEX_STALE}:lag={lag}d"));
                    }
                }
            }
        }
    }

    let mut gaps = Vec::new();
    if treasury.status != Status::Available {
        gaps.push(format!(
            "us_treasury:{}",
            treasury.reason.as_deref().unwrap_or(R_TREASURY_UNAVAILABLE)
        ));
    }
    if fx.status != Status::Available {
        gaps.push(format!(
            "fx_usd_cny:{}",
            fx.reason.as_deref().unwrap_or(R_FX_UNAVAILABLE)
        ));
    }
    for idx in &indices {
        if idx.status != Status::Available {
            gaps.push(format!(
                "{}:{}",
                idx.code,
                idx.reason.as_deref().unwrap_or(R_INDEX_UNAVAILABLE)
            ));
        }
        gaps.push(format!("{}:valuation:{}", idx.code, idx.valuation_reason));
    }
    for etf in &qdii_etfs {
        if etf.premium_status != Status::Available {
            gaps.push(format!(
                "qdii_{}:{}",
                etf.fund_code,
                etf.premium_reason.as_deref().unwrap_or("QDII_PREMIUM_UNAVAILABLE")
            ));
        }
    }

    let notes = vec![
        "独立海外域：不复用 A 股 PE / 股息 / 股债差，不进入 A 股 ETF 罗盘。".to_string(),
        "美债收益率来自 U.S. Department of the Treasury 官方 par yield 与 TIPS real yield，不使用商业聚合器替代。".to_string(),
        "标普500 / 纳斯达克100 官方指数估值未获许可，估值字段恒为 missing（OVERSEAS_INDEX_VALUATION_UNLICENSED），不找第三方冒充。".to_string(),
        "美股日历依据 NYSE Rule 7.2 常规节假日与美东夏令时（EST/EDT）计算目标交易日与滞后；未来突发性临时休市无法预知。".to_string(),
        "双时区提醒：美债与美股指数为 America/New_York 交易日；A 股 QDII 收盘价与人民币净值为 Asia/Shanghai 口径，QDII 折溢价严格按同日同币种（CNY）计算，净值 T+1/T+2 滞后时标 stale。".to_string(),
        "只提供海外事实观测与风险边界，不构成任何投资建议或收益保证。".to_string(),
    ];

    OverseasResearchSnapshot {
        schema: OVERSEAS_SCHEMA.to_string(),
        generated_at: data::now_cst().format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
        us_timezone: US_TIMEZONE.to_string(),
        cn_timezone: CN_TIMEZONE.to_string(),
        us_calendar,
        treasury,
        fx,
        indices,
        qdii_etfs,
        overlap_warning: OVERLAP_WARNING.to_string(),
        gaps,
        notes,
    }
}

// ---------- 在线只读抓取（复用 SSRF 守卫与隔离缓存） ----------

fn fetch_treasury_year_csv(curve_type: &str, year: i32) -> Result<String, String> {
    let url = format!(
        "https://home.treasury.gov/resource-center/data-chart-center/interest-rates/daily-treasury-rates.csv/{year}/all?type={curve_type}&field_tdr_date_value={year}&page&_format=csv"
    );
    data::http_text_with_timeout(
        &url,
        Some("https://home.treasury.gov/"),
        "us_treasury",
        DatasetId::UsTreasury,
        20,
    )
    .map_err(|e| format!("{e:#}"))
}

fn fetch_treasury_cached() -> UsTreasuryView {
    let year = data::now_cst().year();
    let par_rows = data::cached_json_with(&format!("overseas_ust_par_{year}"), false, || {
        let text = fetch_treasury_year_csv("daily_treasury_yield_curve", year)
            .or_else(|_| fetch_treasury_year_csv("daily_treasury_yield_curve", year - 1))
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        parse_treasury_par_yield_csv(&text).map_err(|e| anyhow::anyhow!("{e}"))
    })
    .map(|c| c.value)
    .unwrap_or_default();

    let real_rows = data::cached_json_with(&format!("overseas_ust_real_{year}"), false, || {
        let text = fetch_treasury_year_csv("daily_treasury_real_yield_curve", year)
            .or_else(|_| fetch_treasury_year_csv("daily_treasury_real_yield_curve", year - 1))
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        parse_treasury_real_yield_csv(&text).map_err(|e| anyhow::anyhow!("{e}"))
    })
    .map(|c| c.value)
    .unwrap_or_default();

    build_treasury_view(&par_rows, &real_rows)
}

fn fetch_fx_cached() -> FxUsdCnyView {
    if let Ok(cached) = data::cached_json_with("overseas_fx_cfets_usdcny", false, || {
        let text = data::http_text(
            "https://www.chinamoney.com.cn/r/cms/www/chinamoney/data/fx/ccpr.json",
            Some("https://www.chinamoney.com.cn/"),
            "cfets",
            DatasetId::FxUsdCny,
        )?;
        parse_cfets_usd_cny(&text).map_err(|e| anyhow::anyhow!("{e}"))
    }) {
        return cached.value;
    }
    // 备源：东财离岸 USDCNH，明确标 offshore_spot_fallback，绝不冒充 CFETS 官方中间价。
    if let Ok(cached) = data::cached_json_with("overseas_fx_usdcnh_fallback", false, || {
        let url = "https://push2his.eastmoney.com/api/qt/stock/kline/get?secid=133.USDCNH&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56,f57&klt=101&fqt=0&end=20500101&lmt=5";
        let text = data::http_text(
            url,
            Some("https://quote.eastmoney.com/"),
            "eastmoney",
            DatasetId::FxUsdCny,
        )?;
        let series = data::parse_eastmoney_kline_series(&text)?;
        let (date, rate) = series
            .last()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("USDCNH_EMPTY"))?;
        Ok(FxUsdCnyView {
            status: Status::Available,
            pair: "USD/CNH".to_string(),
            rate: Some(rate),
            as_of: Some(date),
            published_at: None,
            timezone: CN_TIMEZONE.to_string(),
            source: "eastmoney_usdcnh".to_string(),
            kind: "offshore_spot_fallback".to_string(),
            reason: Some("CFETS_UNAVAILABLE_USING_OFFSHORE_SPOT".to_string()),
        })
    }) {
        return cached.value;
    }
    FxUsdCnyView {
        status: Status::Missing,
        pair: "USD/CNY".to_string(),
        rate: None,
        as_of: None,
        published_at: None,
        timezone: CN_TIMEZONE.to_string(),
        source: "cfets_official".to_string(),
        kind: "central_parity".to_string(),
        reason: Some(R_FX_UNAVAILABLE.to_string()),
    }
}

fn fetch_overseas_index(code: &str, name: &str, secid: &str) -> OverseasIndexView {
    let key = format!("overseas_idx_{code}_260");
    match data::cached_json_with(&key, false, || {
        let url = format!(
            "https://push2his.eastmoney.com/api/qt/stock/kline/get?secid={secid}&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56,f57&klt=101&fqt=0&end=20500101&lmt=260"
        );
        let text = data::http_text(
            &url,
            Some("https://quote.eastmoney.com/"),
            "eastmoney",
            DatasetId::OverseasIndex,
        )?;
        data::parse_eastmoney_kline_points(&text, 260)
    }) {
        Ok(cached) => build_overseas_index_view(code, name, secid, &cached.value, None),
        Err(e) => build_overseas_index_view(code, name, secid, &[], Some(&format!("{e:#}"))),
    }
}

/// 生产只读入口（Tauri / `--serve` 共用）：不写业务持仓/数据库，仅读隔离缓存或公开源。
pub fn get_overseas_research() -> Result<OverseasResearchSnapshot, String> {
    let treasury = fetch_treasury_cached();
    let fx = fetch_fx_cached();
    let indices = vec![
        fetch_overseas_index("SPX", "标普500", "100.SPX"),
        fetch_overseas_index("NDX100", "纳斯达克100", "100.NDX100"),
    ];
    let eval_date = data::current_kline_target();
    let mut qdii_etfs = Vec::with_capacity(QDII_SPECS.len());
    for &spec in QDII_SPECS {
        let daily = data::etf_daily_with_amount(spec.fund_code, 60)
            .map(|c| c.value)
            .unwrap_or_default();
        let nav = data::etf_nav_rows(spec.fund_code, eval_date)
            .map(|(rows, _, _)| rows)
            .unwrap_or_default();
        qdii_etfs.push(build_qdii_etf_view(spec, &daily, &nav, eval_date));
    }
    Ok(assemble_overseas_snapshot(treasury, fx, indices, qdii_etfs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_us_treasury_par_and_real_yield_csv_and_computes_same_day_spreads() {
        let par_csv = "\u{feff}Date,\"1 Mo\",\"2 Yr\",\"10 Yr\"\n12/18/2026,4.31,4.81,4.98\n12/17/2026,4.30,4.85,4.90\n";
        let real_csv = "Date,\"5 YR\",\"10 YR\"\n12/18/2026,2.69,2.84\n";
        let par = parse_treasury_par_yield_csv(par_csv).unwrap();
        let real = parse_treasury_real_yield_csv(real_csv).unwrap();
        assert_eq!(par.len(), 2);
        assert_eq!(par[0].date, "2026-12-17");
        assert_eq!(par[1].date, "2026-12-18");
        let view = build_treasury_view(&par, &real);
        assert_eq!(view.status, Status::Available);
        assert_eq!(view.as_of.as_deref(), Some("2026-12-18"));
        assert_eq!(view.timezone, US_TIMEZONE);
        assert!((view.spread_2s10s_pp.unwrap() - 0.17).abs() < 1e-9);
        assert!((view.breakeven10_pct.unwrap() - 2.14).abs() < 1e-9);

        // 跨日 TIPS 不得与不同日名义 10Y 相减得出伪 breakeven。
        let stale_real = parse_treasury_real_yield_csv("Date,\"10 YR\"\n12/15/2026,2.80\n").unwrap();
        let mismatched = build_treasury_view(&par, &stale_real);
        assert!(mismatched.breakeven10_pct.is_none());
        assert_eq!(mismatched.tips_as_of.as_deref(), Some("2026-12-15"));
    }

    #[test]
    fn parses_cfets_official_usd_cny_central_parity() {
        let json = r#"{"data":{"lastDate":"2026-12-21 9:15"},"records":[{"vrtEName":"EUR/CNY","price":"7.50"},{"vrtEName":"USD/CNY","vrtName":"美元/人民币","price":"6.7083"}]}"#;
        let fx = parse_cfets_usd_cny(json).unwrap();
        assert_eq!(fx.status, Status::Available);
        assert_eq!(fx.pair, "USD/CNY");
        assert_eq!(fx.as_of.as_deref(), Some("2026-12-21"));
        assert_eq!(fx.kind, "central_parity");
        assert!((fx.rate.unwrap() - 6.7083).abs() < 1e-9);
    }

    #[test]
    fn overseas_index_keeps_valuation_unlicensed_and_computes_ma200_only_with_200_bars() {
        let base = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let make_pts = |n: usize| -> Vec<IndexPoint> {
            (0..n)
                .map(|i| IndexPoint {
                    date: (base + chrono::Duration::days(i as i64))
                        .format("%Y-%m-%d")
                        .to_string(),
                    close: 5000.0 + i as f64,
                    volume: 100.0,
                    ..Default::default()
                })
                .collect()
        };
        let short = build_overseas_index_view("SPX", "标普500", "100.SPX", &make_pts(100), None);
        assert_eq!(short.status, Status::Available);
        assert_eq!(short.ma200_status, Status::InsufficientSample);
        assert!(short.ma200.is_none());
        assert_eq!(short.valuation_status, Status::Missing);
        assert_eq!(short.valuation_reason, R_OVERSEAS_VALUATION_UNLICENSED);

        let full = build_overseas_index_view("NDX100", "纳斯达克100", "100.NDX100", &make_pts(220), None);
        assert_eq!(full.ma200_status, Status::Available);
        assert_eq!(full.ma200_position.as_deref(), Some("above"));
        assert_eq!(full.valuation_status, Status::Missing);
        assert_eq!(full.valuation_reason, R_OVERSEAS_VALUATION_UNLICENSED);
    }

    #[test]
    fn qdii_premium_enforces_same_day_cny_and_flags_nav_lag_as_stale() {
        let eval = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let daily = vec![
            IndexPoint {
                date: "2026-12-18".into(),
                close: 2.50,
                amount_yi: Some(3.0),
                ..Default::default()
            },
            IndexPoint {
                date: "2026-12-21".into(),
                close: 2.60,
                amount_yi: Some(3.2),
                ..Default::default()
            },
        ];
        // 净值滞后于最新 A 股收盘日（QDII 典型 T+1/T+2 场景）→ 必须标 stale / NAV_LAGS_CLOSE，严禁拿 12-21 收盘除以 12-18 净值。
        let lagged_nav = vec![(NaiveDate::from_ymd_opt(2026, 12, 18).unwrap(), 2.48, false)];
        let view = build_qdii_etf_view(QDII_SPECS[0], &daily, &lagged_nav, eval);
        assert_eq!(view.currency, "CNY");
        assert_eq!(view.premium_status, Status::Stale);
        assert_eq!(view.premium_reason.as_deref(), Some("NAV_LAGS_CLOSE"));
        // 历史共同日 12-18: (2.50 / 2.48 - 1) * 100 ≈ +0.806%（而非错误的 2.60/2.48 = +4.84%）
        assert!((view.premium_pct.unwrap() - ((2.50 / 2.48 - 1.0) * 100.0)).abs() < 1e-6);

        // 同日净值齐备 → available
        let same_day_nav = vec![
            (NaiveDate::from_ymd_opt(2026, 12, 18).unwrap(), 2.48, false),
            (NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(), 2.55, false),
        ];
        let ok = build_qdii_etf_view(QDII_SPECS[0], &daily, &same_day_nav, eval);
        assert_eq!(ok.premium_status, Status::Available);
        assert!((ok.premium_pct.unwrap() - ((2.60 / 2.55 - 1.0) * 100.0)).abs() < 1e-6);
    }

    #[test]
    fn assembled_snapshot_includes_overlap_warning_and_zero_directive_words() {
        let snap = assemble_overseas_snapshot(
            build_treasury_view(&[], &[]),
            FxUsdCnyView {
                status: Status::Missing,
                pair: "USD/CNY".into(),
                rate: None,
                as_of: None,
                published_at: None,
                timezone: CN_TIMEZONE.into(),
                source: "cfets_official".into(),
                kind: "central_parity".into(),
                reason: Some(R_FX_UNAVAILABLE.into()),
            },
            vec![build_overseas_index_view("SPX", "标普500", "100.SPX", &[], None)],
            vec![],
        );
        assert!(snap.overlap_warning.contains("重叠"));
        let json = serde_json::to_string(&snap).unwrap();
        for banned in ["建议买入", "建议卖出", "加仓", "减仓", "目标价", "承诺收益"] {
            assert!(!json.contains(banned), "海外域输出不得含禁用词：{banned}");
        }
    }

    #[test]
    fn nyse_calendar_freshness_respects_holidays_and_flags_true_stale_lag() {
        let july6_after_close = NaiveDate::from_ymd_opt(2026, 7, 6)
            .unwrap()
            .and_hms_opt(21, 0, 0)
            .unwrap()
            .and_utc();
        let clk = us_calendar::us_market_clock(july6_after_close);
        assert_eq!(clk.target_trade_date, "2026-07-06");

        let fx_ok = FxUsdCnyView {
            status: Status::Available,
            pair: "USD/CNY".into(),
            rate: Some(6.71),
            as_of: Some("2026-07-06".into()),
            published_at: Some("2026-07-06 09:15".into()),
            timezone: CN_TIMEZONE.into(),
            source: "cfets_official".into(),
            kind: "central_parity".into(),
            reason: None,
        };

        // 2026-07-02（周四）相对 2026-07-06（周一），中间 07-03 为独立日调休、07-04/05 周末，仅隔 1 个交易日，不得误标 stale。
        let par_recent = vec![TreasuryParRow {
            date: "2026-07-02".into(),
            y2_pct: Some(4.5),
            y10_pct: Some(4.8),
        }];
        let idx_recent = vec![IndexPoint {
            date: "2026-07-02".into(),
            close: 7000.0,
            ..Default::default()
        }];
        let ok_snap = assemble_overseas_snapshot_at(
            clk.clone(),
            build_treasury_view(&par_recent, &[]),
            fx_ok.clone(),
            vec![build_overseas_index_view("SPX", "标普500", "100.SPX", &idx_recent, None)],
            vec![],
        );
        assert_eq!(ok_snap.treasury.status, Status::Available);
        assert_eq!(ok_snap.indices[0].status, Status::Available);

        // 滞后 ≥2 个交易日（指数）与 ≥3 个交易日（美债）必须诚实降级为 stale 并记入 gaps。
        let par_old = vec![TreasuryParRow {
            date: "2026-06-30".into(),
            y2_pct: Some(4.5),
            y10_pct: Some(4.8),
        }];
        let idx_old = vec![IndexPoint {
            date: "2026-07-01".into(),
            close: 6950.0,
            ..Default::default()
        }];
        let stale_snap = assemble_overseas_snapshot_at(
            clk,
            build_treasury_view(&par_old, &[]),
            fx_ok,
            vec![build_overseas_index_view("SPX", "标普500", "100.SPX", &idx_old, None)],
            vec![],
        );
        assert_eq!(stale_snap.treasury.status, Status::Stale);
        assert!(stale_snap.treasury.reason.as_deref().unwrap().starts_with(R_TREASURY_STALE));
        assert_eq!(stale_snap.indices[0].status, Status::Stale);
        assert!(stale_snap.indices[0].reason.as_deref().unwrap().starts_with(R_INDEX_STALE));
        assert!(stale_snap.gaps.iter().any(|g| g.contains(R_TREASURY_STALE)));
        assert!(stale_snap.gaps.iter().any(|g| g.contains(R_INDEX_STALE)));
    }
}
