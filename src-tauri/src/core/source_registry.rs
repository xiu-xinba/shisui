//! Phase 3 可执行多源路由层（`SourceRouter` + 10 分钟/3 次失败/5 分钟冷却熔断器）。
//!
//! 按 `priority` 顺序调度主源与备源，支持指定首选源序列（如 399006 优先走 CNIndex/Danjuan）、
//! 短时熔断跳过，以及全源失败时的本地 SQLite 优雅降级。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BREAKER_WINDOW_SECS: i64 = 600;
pub const BREAKER_FAILURE_THRESHOLD: u32 = 3;
pub const BREAKER_COOLDOWN_SECS: i64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DatasetId {
    IndexDaily,
    Quotes,
    Breadth,
    IndexPe,
    IndexPb,
    IndexDividend,
    Bond10,
    Margin,
    AhPremium,
    EtfDaily,
    EtfNav,
    StockFinancials,
    IndexConstituents,
    IndexWeights,
    EtfShares,
    StockDaily,
    BreadthMa200,
    Announcements,
    UsTreasury,
    FxUsdCny,
    OverseasIndex,
}

impl DatasetId {
    pub fn as_str(self) -> &'static str {
        match self {
            DatasetId::IndexDaily => "IndexDaily",
            DatasetId::Quotes => "Quotes",
            DatasetId::Breadth => "Breadth",
            DatasetId::IndexPe => "IndexPe",
            DatasetId::IndexPb => "IndexPb",
            DatasetId::IndexDividend => "IndexDividend",
            DatasetId::Bond10 => "Bond10",
            DatasetId::Margin => "Margin",
            DatasetId::AhPremium => "AhPremium",
            DatasetId::EtfDaily => "EtfDaily",
            DatasetId::EtfNav => "EtfNav",
            DatasetId::StockFinancials => "StockFinancials",
            DatasetId::IndexConstituents => "IndexConstituents",
            DatasetId::IndexWeights => "IndexWeights",
            DatasetId::EtfShares => "EtfShares",
            DatasetId::StockDaily => "StockDaily",
            DatasetId::BreadthMa200 => "BreadthMa200",
            DatasetId::Announcements => "Announcements",
            DatasetId::UsTreasury => "UsTreasury",
            DatasetId::FxUsdCny => "FxUsdCny",
            DatasetId::OverseasIndex => "OverseasIndex",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DatasetId::IndexDaily => "指数日线",
            DatasetId::Quotes => "实时报价",
            DatasetId::Breadth => "市场涨跌家数",
            DatasetId::IndexPe => "指数 PE",
            DatasetId::IndexPb => "指数 PB",
            DatasetId::IndexDividend => "指数股息率",
            DatasetId::Bond10 => "10Y 国债收益率",
            DatasetId::Margin => "两融数据",
            DatasetId::AhPremium => "AH 股溢价",
            DatasetId::EtfDaily => "ETF 日线成交额",
            DatasetId::EtfNav => "ETF 净值与分红",
            DatasetId::StockFinancials => "个股多期财报",
            DatasetId::IndexConstituents => "指数成分快照",
            DatasetId::IndexWeights => "指数权重快照",
            DatasetId::EtfShares => "ETF 份额",
            DatasetId::StockDaily => "个股前复权日线",
            DatasetId::BreadthMa200 => "沪深300 MA200 广度",
            DatasetId::Announcements => "公告元数据",
            DatasetId::UsTreasury => "美债官方收益率曲线",
            DatasetId::FxUsdCny => "美元兑人民币汇率",
            DatasetId::OverseasIndex => "海外指数日线",
        }
    }

    pub fn all() -> &'static [DatasetId] {
        &[
            DatasetId::IndexDaily,
            DatasetId::Quotes,
            DatasetId::Breadth,
            DatasetId::IndexPe,
            DatasetId::IndexPb,
            DatasetId::IndexDividend,
            DatasetId::Bond10,
            DatasetId::Margin,
            DatasetId::AhPremium,
            DatasetId::EtfDaily,
            DatasetId::EtfNav,
            DatasetId::StockFinancials,
            DatasetId::IndexConstituents,
            DatasetId::IndexWeights,
            DatasetId::EtfShares,
            DatasetId::StockDaily,
            DatasetId::BreadthMa200,
            DatasetId::Announcements,
            DatasetId::UsTreasury,
            DatasetId::FxUsdCny,
            DatasetId::OverseasIndex,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DatasetPriority {
    pub dataset: DatasetId,
    pub priority: u8,
}

const fn dp(dataset: DatasetId, priority: u8) -> DatasetPriority {
    DatasetPriority { dataset, priority }
}

#[derive(Clone, Copy, Debug)]
pub struct SourceSpec {
    pub id: &'static str,
    /// 同一 source 对不同 dataset 可有不同优先级（0 最高）。
    pub datasets: &'static [DatasetPriority],
    #[allow(dead_code)]
    pub cadence: &'static str,
    pub license_url: Option<&'static str>,
    pub license_note: &'static str,
    pub enabled: bool,
}

pub static SOURCES: &[SourceSpec] = &[
    SourceSpec {
        id: "csindex",
        datasets: &[
            dp(DatasetId::IndexDaily, 0),
            dp(DatasetId::IndexPe, 0),
            dp(DatasetId::IndexDividend, 0),
        ],
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "sina",
        datasets: &[
            dp(DatasetId::IndexDaily, 1),
            dp(DatasetId::Quotes, 0),
            dp(DatasetId::EtfDaily, 0),
        ],
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "tencent",
        datasets: &[
            dp(DatasetId::IndexDaily, 2),
            dp(DatasetId::EtfDaily, 1),
        ],
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对（仅备源）",
        enabled: true,
    },
    SourceSpec {
        id: "cnindex",
        datasets: &[dp(DatasetId::IndexDaily, 3)],
        cadence: "日频",
        license_url: None,
        license_note: "深证/国证指数公开接口，需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "danjuan",
        datasets: &[
            dp(DatasetId::IndexPe, 2),
            dp(DatasetId::IndexPb, 0),
            dp(DatasetId::IndexDividend, 1),
        ],
        cadence: "周频+日快照",
        license_url: None,
        license_note: "公开估值聚合接口，需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "eastmoney",
        datasets: &[
            dp(DatasetId::Breadth, 0),
            dp(DatasetId::Bond10, 0),
            dp(DatasetId::Margin, 0),
            dp(DatasetId::AhPremium, 0),
            dp(DatasetId::EtfDaily, 2),
            dp(DatasetId::FxUsdCny, 1),
            dp(DatasetId::OverseasIndex, 0),
        ],
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "legu",
        datasets: &[dp(DatasetId::Breadth, 1)],
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对（仅备源）",
        enabled: true,
    },
    SourceSpec {
        id: "eastmoney_fund",
        datasets: &[dp(DatasetId::EtfNav, 0)],
        cadence: "日频-T+1",
        license_url: None,
        license_note: "需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "tiantian",
        datasets: &[dp(DatasetId::EtfNav, 1)],
        cadence: "日频-T+1",
        license_url: None,
        license_note: "天天基金/东财F10净值备源，需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "eastmoney_f10",
        datasets: &[dp(DatasetId::StockFinancials, 0)],
        cadence: "季度/年度",
        license_url: None,
        license_note: "东方财富 F10 公开财报数据，需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "csindex_official",
        datasets: &[dp(DatasetId::IndexConstituents, 0), dp(DatasetId::IndexWeights, 0)],
        cadence: "当前快照（手动/按需）",
        license_url: None,
        license_note: "中证指数官网公开文件；无明确再分发许可，仅本地缓存/研究对照，不内嵌或重分发原始文件",
        enabled: true,
    },
    SourceSpec {
        id: "sse_official",
        datasets: &[dp(DatasetId::EtfShares, 0)],
        cadence: "按日（T 日清算后/次日）",
        license_url: None,
        license_note: "上交所页面内部查询接口，非正式开放 API；字段/接口变化显式失败，需逐源核对许可与限流",
        enabled: true,
    },
    SourceSpec {
        id: "eastmoney_qfq",
        datasets: &[dp(DatasetId::StockDaily, 0), dp(DatasetId::BreadthMa200, 0)],
        cadence: "日频（按需，仅广度计算）",
        license_url: None,
        license_note: "东财公开行情网页接口（fqt=1 前复权），需逐源核对许可与限流；仅缓存本地计算结果/日线，作为 HS300 等权广度证据",
        enabled: true,
    },
    SourceSpec {
        id: "cninfo_public_query",
        datasets: &[dp(DatasetId::Announcements, 0)],
        cadence: "opt-in 按需（不默认运行/不自动批量）",
        license_url: None,
        license_note: "巨潮资讯公告查询页面内部接口；无公开开放 API 许可，仅存元数据/链接/哈希，不抓 PDF 正文、不重分发，需条款复核",
        enabled: true,
    },
    SourceSpec {
        id: "us_treasury",
        datasets: &[dp(DatasetId::UsTreasury, 0)],
        cadence: "美东交易日盘后（每日 par yield 与 TIPS real yield CSV）",
        license_url: Some("https://home.treasury.gov/policy-issues/financing-the-government/interest-rate-statistics"),
        license_note: "美国财政部公开政府数据（U.S. Government public domain）；仅本地研究使用，不替代商业许可数据",
        enabled: true,
    },
    SourceSpec {
        id: "cfets",
        datasets: &[dp(DatasetId::FxUsdCny, 0)],
        cadence: "中国银行间交易日 09:15 CST（人民币汇率中间价）",
        license_url: Some("https://www.chinamoney.com.cn/chinese/bkccpr/"),
        license_note: "中国外汇交易中心（CFETS）官方人民币汇率中间价公开接口；仅本地研究对照，不重分发",
        enabled: true,
    },
];

/// 某数据集内启用的源，按 priority 升序（0 最高优先）。
pub fn sources_for(dataset: DatasetId) -> Vec<&'static SourceSpec> {
    let mut list: Vec<(&'static SourceSpec, u8)> = SOURCES
        .iter()
        .filter(|s| s.enabled)
        .filter_map(|s| {
            s.datasets
                .iter()
                .find(|d| d.dataset == dataset)
                .map(|d| (s, d.priority))
        })
        .collect();
    list.sort_by_key(|(s, priority)| (*priority, s.id));
    list.into_iter().map(|(s, _)| s).collect()
}

pub fn find_source(id: &str) -> Option<&'static SourceSpec> {
    SOURCES.iter().find(|s| s.id == id)
}

#[derive(Clone, Debug, Default)]
struct BreakerEntry {
    failures: u32,
    window_start_secs: i64,
    cooldown_until_secs: Option<i64>,
}

/// 外部数据源短时熔断器：同一源 10 分钟内连续失败 ≥3 次，冷却 5 分钟。
/// 熔断状态按 (dataset, source) 隔离：同一上游源在不同数据用途上的失败互不污染。
#[derive(Debug, Default)]
pub struct CircuitBreaker {
    state: Mutex<HashMap<(DatasetId, String), BreakerEntry>>,
}

impl CircuitBreaker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self, dataset: DatasetId, source_id: &str, now_secs: i64) -> bool {
        let key = (dataset, source_id.to_string());
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = guard.get_mut(&key) else {
            return false;
        };
        if let Some(until) = entry.cooldown_until_secs {
            if now_secs < until {
                return true;
            }
            // 冷却期结束，重置计数进入半开试探。
            entry.cooldown_until_secs = None;
            entry.failures = 0;
            entry.window_start_secs = now_secs;
        }
        false
    }

    pub fn record_success(&self, dataset: DatasetId, source_id: &str) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&(dataset, source_id.to_string()));
    }

    pub fn record_failure(&self, dataset: DatasetId, source_id: &str, now_secs: i64) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry((dataset, source_id.to_string())).or_default();
        if entry.failures == 0 || now_secs - entry.window_start_secs > BREAKER_WINDOW_SECS {
            entry.failures = 1;
            entry.window_start_secs = now_secs;
            entry.cooldown_until_secs = None;
            return false;
        }
        entry.failures = entry.failures.saturating_add(1);
        if entry.failures >= BREAKER_FAILURE_THRESHOLD {
            entry.cooldown_until_secs = Some(now_secs + BREAKER_COOLDOWN_SECS);
            return true;
        }
        false
    }
}

#[derive(Clone, Debug)]
pub struct RouteAttempt {
    pub source_id: String,
    #[allow(dead_code)]
    pub ok: bool,
    #[allow(dead_code)]
    pub skipped_circuit_open: bool,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct RouteOutcome<T> {
    pub value: T,
    pub active_source: String,
    pub stale: bool,
    pub fallback_reason: Option<String>,
    pub degraded_note: Option<String>,
    #[allow(dead_code)]
    pub attempts: Vec<RouteAttempt>,
}

/// 可执行数据源路由器：按登记顺序/首选列表调度，自动熔断与 SQLite 降级。
pub struct SourceRouter {
    breaker: CircuitBreaker,
}

impl SourceRouter {
    pub fn new() -> Self {
        Self {
            breaker: CircuitBreaker::new(),
        }
    }

    pub fn global() -> &'static SourceRouter {
        static ROUTER: OnceLock<SourceRouter> = OnceLock::new();
        ROUTER.get_or_init(SourceRouter::new)
    }

    pub fn is_source_open(&self, dataset: DatasetId, source_id: &str) -> bool {
        self.breaker.is_open(dataset, source_id, now_unix_secs())
    }

    pub fn record_source_success(&self, dataset: DatasetId, source_id: &str) {
        self.breaker.record_success(dataset, source_id);
    }

    pub fn record_source_failure(&self, dataset: DatasetId, source_id: &str) {
        self.breaker.record_failure(dataset, source_id, now_unix_secs());
    }

    pub fn ordered_sources(&self, dataset: DatasetId, preferred: Option<&[&str]>) -> Vec<&'static str> {
        let registered: Vec<&'static str> = sources_for(dataset).into_iter().map(|s| s.id).collect();
        let Some(pref) = preferred else {
            return registered;
        };
        let mut out = Vec::with_capacity(pref.len().min(registered.len()));
        for id in pref {
            if let Some(found) = registered.iter().copied().find(|r| r == id) {
                if !out.contains(&found) {
                    out.push(found);
                }
            }
        }
        out
    }

    pub fn route<T, F, D>(
        &self,
        dataset: DatasetId,
        _symbol: &str,
        preferred: Option<&[&str]>,
        try_source: F,
        db_fallback: D,
    ) -> Result<RouteOutcome<T>, String>
    where
        F: FnMut(&str) -> Result<T, String>,
        D: FnOnce() -> Result<Option<(T, String)>, String>,
    {
        self.route_at(dataset, now_unix_secs(), preferred, try_source, db_fallback)
    }

    pub fn route_at<T, F, D>(
        &self,
        dataset: DatasetId,
        now_secs: i64,
        preferred: Option<&[&str]>,
        mut try_source: F,
        db_fallback: D,
    ) -> Result<RouteOutcome<T>, String>
    where
        F: FnMut(&str) -> Result<T, String>,
        D: FnOnce() -> Result<Option<(T, String)>, String>,
    {
        let candidates = self.ordered_sources(dataset, preferred);
        let mut attempts = Vec::new();
        let mut primary_err: Option<String> = None;

        for source_id in candidates {
            if matches!(source_id, "tushare" | "lixinger")
                && crate::core::app_prefs::raw_data_token(source_id).is_none()
            {
                attempts.push(RouteAttempt {
                    source_id: source_id.to_string(),
                    ok: false,
                    skipped_circuit_open: false,
                    message: "PRO_TOKEN_NOT_CONFIGURED".to_string(),
                });
                continue;
            }
            if self.breaker.is_open(dataset, source_id, now_secs) {
                attempts.push(RouteAttempt {
                    source_id: source_id.to_string(),
                    ok: false,
                    skipped_circuit_open: true,
                    message: "CIRCUIT_OPEN".to_string(),
                });
                if primary_err.is_none() {
                    primary_err = Some(format!("{source_id}: 熔断冷却中"));
                }
                continue;
            }
            match try_source(source_id) {
                Ok(value) => {
                    self.breaker.record_success(dataset, source_id);
                    attempts.push(RouteAttempt {
                        source_id: source_id.to_string(),
                        ok: true,
                        skipped_circuit_open: false,
                        message: "OK".to_string(),
                    });
                    return Ok(RouteOutcome {
                        value,
                        active_source: source_id.to_string(),
                        stale: false,
                        fallback_reason: primary_err,
                        degraded_note: None,
                        attempts,
                    });
                }
                Err(err) => {
                    self.breaker.record_failure(dataset, source_id, now_secs);
                    if primary_err.is_none() {
                        primary_err = Some(format!("{source_id}: {err}"));
                    }
                    attempts.push(RouteAttempt {
                        source_id: source_id.to_string(),
                        ok: false,
                        skipped_circuit_open: false,
                        message: err,
                    });
                }
            }
        }

        if let Ok(Some((value, latest_date))) = db_fallback() {
            return Ok(RouteOutcome {
                value,
                active_source: "sqlite_local".to_string(),
                stale: true,
                fallback_reason: Some("ALL_ONLINE_SOURCES_FAILED".to_string()),
                degraded_note: Some(format!(
                    "在线源暂不可用，当前展示本地库截至 {latest_date} 数据"
                )),
                attempts,
            });
        }

        let summary = attempts
            .iter()
            .map(|a| format!("{}: {}", a.source_id, a.message))
            .collect::<Vec<_>>()
            .join("；");
        Err(format!("{} 全部在线源失败且无可用本地库：{summary}", dataset.as_str()))
    }
}

impl Default for SourceRouter {
    fn default() -> Self {
        Self::new()
    }
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn source_ids_are_unique() {
        let mut ids = HashSet::new();
        for s in SOURCES {
            assert!(ids.insert(s.id), "source id 重复：{}", s.id);
        }
    }

    #[test]
    fn every_dataset_has_enabled_source() {
        for d in DatasetId::all() {
            assert!(
                SOURCES
                    .iter()
                    .any(|s| s.enabled && s.datasets.iter().any(|entry| entry.dataset == *d)),
                "{} 没有启用的源",
                d.as_str()
            );
        }
    }

    #[test]
    fn priority_unique_per_dataset_and_no_duplicate_pair() {
        for d in DatasetId::all() {
            let mut priorities = HashSet::new();
            for s in SOURCES.iter() {
                for entry in s.datasets.iter().filter(|entry| entry.dataset == *d) {
                    assert!(
                        priorities.insert(entry.priority),
                        "{} 内 priority {} 重复（{}）",
                        d.as_str(),
                        entry.priority,
                        s.id
                    );
                }
            }
        }
        let mut pairs = HashSet::new();
        for s in SOURCES {
            for entry in s.datasets {
                assert!(
                    pairs.insert((s.id, entry.dataset)),
                    "重复登记 {} x {}",
                    s.id,
                    entry.dataset.as_str()
                );
            }
        }
    }

    #[test]
    fn sources_for_returns_per_dataset_priority_order() {
        let daily = sources_for(DatasetId::IndexDaily);
        assert_eq!(
            daily.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["csindex", "sina", "tencent", "cnindex"]
        );
        assert_eq!(
            sources_for(DatasetId::Breadth).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["eastmoney", "legu"]
        );
        assert_eq!(
            sources_for(DatasetId::EtfDaily).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["sina", "tencent", "eastmoney"]
        );
        assert_eq!(
            sources_for(DatasetId::EtfNav).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["eastmoney_fund", "tiantian"]
        );
        assert_eq!(
            sources_for(DatasetId::IndexPe).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["csindex", "danjuan"]
        );
        assert_eq!(
            sources_for(DatasetId::IndexPb).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["danjuan"]
        );
        assert_eq!(
            sources_for(DatasetId::IndexDividend).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["csindex", "danjuan"]
        );
        assert_eq!(
            sources_for(DatasetId::Bond10).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["eastmoney"]
        );
        assert_eq!(
            sources_for(DatasetId::StockFinancials).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["eastmoney_f10"]
        );
        assert_eq!(
            sources_for(DatasetId::Margin).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["eastmoney"]
        );
        assert_eq!(
            sources_for(DatasetId::AhPremium).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["eastmoney"]
        );
        assert_eq!(
            sources_for(DatasetId::Quotes).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["sina"]
        );
        assert_eq!(
            sources_for(DatasetId::UsTreasury).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["us_treasury"]
        );
        assert_eq!(
            sources_for(DatasetId::FxUsdCny).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["cfets", "eastmoney"]
        );
        assert_eq!(
            sources_for(DatasetId::OverseasIndex).iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["eastmoney"]
        );
    }

    #[test]
    fn unverified_licenses_do_not_fake_urls() {
        for s in SOURCES {
            if s.license_url.is_some() {
                continue;
            }
            assert!(!s.license_note.is_empty(), "{} 缺许可说明", s.id);
        }
    }

    #[test]
    fn source_router_failover_and_circuit_breaker_and_sqlite_degradation() {
        let router = SourceRouter::new();
        let mut calls = Vec::new();
        // 1. 主源失败自动切备源（第 1、2、3 次失败于 10 分钟窗口内，第 3 次触发熔断）。
        for step in 0..3 {
            let t = 10_000 + step * 30;
            let outcome = router
                .route_at(
                    DatasetId::Breadth,
                    t,
                    None,
                    |src| {
                        calls.push((t, src.to_string()));
                        if src == "eastmoney" {
                            Err("HTTP 429".into())
                        } else {
                            Ok("legu_ok")
                        }
                    },
                    || Ok(None),
                )
                .expect("备源应兜底成功");
            assert_eq!(outcome.value, "legu_ok");
            assert_eq!(outcome.active_source, "legu");
            assert!(!outcome.stale);
            assert!(outcome.fallback_reason.as_deref().unwrap().contains("eastmoney"));
        }

        // 2. 冷却期内（+60s < 300s）直接跳过 eastmoney，不触发实际调用。
        let t_cool = 10_060 + 60;
        let outcome = router
            .route_at(
                DatasetId::Breadth,
                t_cool,
                None,
                |src| {
                    calls.push((t_cool, src.to_string()));
                    assert_ne!(src, "eastmoney", "熔断冷却期内应直接跳过");
                    Ok("legu_direct")
                },
                || Ok(None),
            )
            .unwrap();
        assert_eq!(outcome.value, "legu_direct");
        assert!(outcome.attempts.iter().any(|a| a.source_id == "eastmoney" && a.skipped_circuit_open));

        // 3. 全部在线源失败时，优雅降级读本地 SQLite 并标 stale = true。
        let degraded = router
            .route_at(
                DatasetId::Breadth,
                10_500,
                None,
                |_src| Err("network offline".into()),
                || Ok(Some(("db_cached_breadth", "2026-12-11".to_string()))),
            )
            .expect("本地 SQLite 兜底应成功");
        assert_eq!(degraded.value, "db_cached_breadth");
        assert!(degraded.stale);
        assert_eq!(degraded.active_source, "sqlite_local");
        assert!(degraded
            .degraded_note
            .as_deref()
            .unwrap()
            .contains("2026-12-11"));
    }

    #[test]
    fn circuit_breaker_is_scoped_per_dataset() {
        let router = SourceRouter::new();
        for step in 0..3 {
            let t = 20_000 + step * 30;
            let outcome = router
                .route_at(
                    DatasetId::Breadth,
                    t,
                    None,
                    |src| {
                        if src == "eastmoney" {
                            Err("HTTP 429".into())
                        } else {
                            Ok("legu_ok")
                        }
                    },
                    || Ok(None),
                )
                .expect("Breadth 备源应成功");
            assert_eq!(outcome.active_source, "legu");
        }

        let mut called = Vec::new();
        let outcome = router
            .route_at(
                DatasetId::EtfDaily,
                20_100,
                Some(&["eastmoney"]),
                |src| {
                    called.push(src.to_string());
                    if src == "eastmoney" {
                        Ok("em_etf_ok")
                    } else {
                        Err("unexpected source".into())
                    }
                },
                || Ok(None),
            )
            .expect("Breadth 上 eastmoney 的熔断不得污染 EtfDaily");
        assert_eq!(outcome.active_source, "eastmoney");
        assert_eq!(called, vec!["eastmoney"]);
        assert!(!outcome
            .attempts
            .iter()
            .any(|a| a.source_id == "eastmoney" && a.skipped_circuit_open));
        // CircuitBreaker 本身也按 dataset 隔离（显式时间，避免依赖系统时钟）。
        let breaker = CircuitBreaker::new();
        for i in 0..3 {
            assert_eq!(
                breaker.record_failure(DatasetId::Breadth, "eastmoney", 30_000 + i * 30),
                i == 2
            );
        }
        assert!(breaker.is_open(DatasetId::Breadth, "eastmoney", 30_100));
        assert!(!breaker.is_open(DatasetId::EtfDaily, "eastmoney", 30_100));
    }

    /// C-05 本地故障注入：真实 loopback TCP 上游依次返回 429、200 半包（Content-Length 不符）、
    /// 超时、503；provider 闭包走真实 ureq HTTP 并解析 JSON，再由生产 SourceRouter 跑主备/熔断/SQLite 降级。
    /// 这是受控本地上游 fixture，不冒充真实公网供应商故障。
    #[test]
    fn source_router_handles_real_local_provider_faults_and_degrades() {
        use std::io::{ErrorKind, Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::time::Duration;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback fixture");
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_server = stop.clone();
        let server = std::thread::spawn(move || {
            let mut primary_calls = 0u32;
            while !stop_server.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                        let mut buf = [0u8; 1024];
                        let _ = stream.read(&mut buf);
                        let req = String::from_utf8_lossy(&buf);
                        let response: Vec<u8> = if req.starts_with("GET /primary ") {
                            primary_calls += 1;
                            match primary_calls {
                                1 => b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                                // 半包：声明 999 字节但实际提前结束，客户端必须视为传输失败。
                                2 => b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 999\r\nConnection: close\r\n\r\n{\"ok\":true}".to_vec(),
                                _ => {
                                    std::thread::sleep(Duration::from_millis(350));
                                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_vec()
                                }
                            }
                        } else if req.starts_with("GET /backup ") {
                            let body = b"{\"ok\":true,\"value\":\"legu_ok\"}";
                            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                            let mut out = head.into_bytes();
                            out.extend_from_slice(body);
                            out
                        } else {
                            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                        };
                        let _ = stream.write_all(&response);
                        let _ = stream.flush();
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_millis(200))
            .build();
        let mut fetch = |src: &str| -> Result<String, String> {
            let path = match src {
                "eastmoney" => "/primary",
                "legu" => "/backup",
                _ => "/down",
            };
            let resp = agent
                .get(&format!("http://{addr}{path}"))
                .call()
                .map_err(|e| format!("transport/status error: {e}"))?;
            let body = resp
                .into_string()
                .map_err(|e| format!("provider body/truncated error: {e}"))?;
            let v: serde_json::Value =
                serde_json::from_str(&body).map_err(|e| format!("provider invalid JSON: {e}"))?;
            if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
                Ok(v["value"].as_str().unwrap_or("").to_string())
            } else {
                Err("provider payload missing ok=true".to_string())
            }
        };
        let router = SourceRouter::new();
        for step in 0..3 {
            let t = 50_000 + step * 30;
            let outcome = router
                .route_at(DatasetId::Breadth, t, None, &mut fetch, || Ok(None))
                .expect("backup should succeed after real local provider failure");
            assert_eq!(outcome.value, "legu_ok");
            assert_eq!(outcome.active_source, "legu");
            assert!(outcome
                .fallback_reason
                .as_deref()
                .unwrap_or("")
                .contains("eastmoney"));
        }
        // 第三次主源失败已触发熔断：冷却内只走备源，并记录 skipped_circuit_open。
        let cooled = router
            .route_at(DatasetId::Breadth, 50_200, None, &mut fetch, || Ok(None))
            .expect("backup should work while primary circuit is open");
        assert_eq!(cooled.active_source, "legu");
        assert!(cooled
            .attempts
            .iter()
            .any(|a| a.source_id == "eastmoney" && a.skipped_circuit_open));

        // 该 fixture 未映射的源都指向 /down → 真实 HTTP 503；主备全失败时降级 SQLite 并标 stale。
        let down_router = SourceRouter::new();
        let mut down_fetch = |_src: &str| -> Result<String, String> {
            agent
                .get(&format!("http://{addr}/down"))
                .call()
                .map_err(|e| format!("HTTP 503 fixture: {e}"))?;
            Ok("unexpected".to_string())
        };
        let degraded = down_router
            .route_at(
                DatasetId::Breadth,
                70_000,
                None,
                &mut down_fetch,
                || Ok(Some(("db_cached_breadth".to_string(), "2026-12-11".to_string()))),
            )
            .expect("all real local providers down should degrade to sqlite");
        assert_eq!(degraded.value, "db_cached_breadth");
        assert_eq!(degraded.active_source, "sqlite_local");
        assert!(degraded.stale);

        // preferred 是显式白名单：未列出的 csindex/cnindex 不得被重新追加，以免误触跨标的熔断。
        let restricted = router.ordered_sources(DatasetId::IndexDaily, Some(&["sina", "tencent"]));
        assert_eq!(restricted, vec!["sina", "tencent"]);

        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }
}
