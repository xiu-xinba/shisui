//! P1.3 交易日历：官方年度休市安排 + K 线推断 + 报告生成门槛。
//!
//! 日历文件：`<data_dir>/calendar/<year>.json`，字段见 [`CalendarFile`]。
//! 2026 年官方日历作为内置资源，首次运行时原子写入数据目录。
//! 官方文件只来自交易所年度休市通知；缺失年份不编造未来开市日。
//! 读取损坏文件时返回 Unknown 和原因，不 panic，也不覆盖原文件。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

/// 内置官方日历年。
pub const BUILTIN_YEAR: i32 = 2026;
const BUILTIN_CALENDAR: &str = include_str!("calendar/2026.json");

/// 与 K 线交叉校验时，超过该数量的不一致即标记 `unreliable`。
#[allow(dead_code)] // P1.3 API：交叉校验由测试和后续数据健康页接线使用。
pub const KLINE_MISMATCH_LIMIT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayStatus {
    Trading,
    Closed,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayInfo {
    pub status: DayStatus,
    pub reason: Option<String>,
}

impl DayInfo {
    fn unknown(reason: impl Into<String>) -> Self {
        Self {
            status: DayStatus::Unknown,
            reason: Some(reason.into()),
        }
    }
}

/// 日历文件 schema。`open_days` 保持原始字符串，解析后校验年份/顺序/重复。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CalendarFile {
    pub year: i32,
    pub market: String,
    pub source: String,
    pub source_urls: Vec<String>,
    pub published_at: String,
    pub generated_at: String,
    pub open_days: Vec<String>,
    pub inferred: bool,
    #[serde(default)]
    pub note: Option<String>,
}

/// 与指数 K 线日期列表的交叉校验结果。
#[allow(dead_code)] // P1.3 API：字段供测试/后续健康页展示。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrossCheckReport {
    pub year: i32,
    pub checked: bool,
    pub coverage: Option<(NaiveDate, NaiveDate)>,
    pub checked_days: usize,
    pub mismatch_count: usize,
    pub mismatch_days: Vec<NaiveDate>,
    pub unreliable: bool,
    pub reason: String,
}

/// 单个年份的已校验日历。
#[allow(dead_code)] // 元数据字段用于核验/诊断；报告门槛只读取状态相关字段。
#[derive(Clone, Debug)]
pub struct YearCalendar {
    pub year: i32,
    pub market: String,
    pub source: String,
    pub source_urls: Vec<String>,
    pub published_at: String,
    pub generated_at: String,
    pub inferred: bool,
    pub unreliable: bool,
    pub issues: Vec<String>,
    pub mismatch_count: usize,
    pub note: Option<String>,
    open_days: BTreeSet<NaiveDate>,
    mismatch_days: BTreeSet<NaiveDate>,
    coverage: Option<(NaiveDate, NaiveDate)>,
}

#[allow(dead_code)] // P1.3 API：单年跨日查询与交叉校验供测试/后续接线使用。
impl YearCalendar {
    pub fn parse(text: &str, expected_year: i32) -> Result<Self, String> {
        let file: CalendarFile = serde_json::from_str(text)
            .map_err(|e| format!("日历 JSON 解析失败：{e}"))?;
        Self::from_file(file, expected_year)
    }

    fn from_file(file: CalendarFile, expected_year: i32) -> Result<Self, String> {
        if file.year != expected_year {
            return Err(format!(
                "日历年份不匹配：文件为 {}，期望 {expected_year}",
                file.year
            ));
        }
        if file.market != "cn" {
            return Err(format!("日历 market 必须为 cn，实际为 {:?}", file.market));
        }
        if file.published_at.trim().is_empty() || file.generated_at.trim().is_empty() {
            return Err("日历缺少 published_at 或 generated_at".to_string());
        }
        match file.source.as_str() {
            "exchange_notice" => {
                if file.inferred {
                    return Err("交易所官方日历不得标记 inferred=true".to_string());
                }
                if file.source_urls.is_empty() {
                    return Err("交易所官方日历缺少 source_urls".to_string());
                }
            }
            "inferred_kline" => {}
            other => {
                return Err(format!(
                    "未知日历来源 {other:?}（只允许 exchange_notice / inferred_kline）"
                ));
            }
        }

        let mut issues = Vec::new();
        let mut unreliable = false;
        if file.source == "inferred_kline" && !file.inferred {
            unreliable = true;
            issues.push("source=inferred_kline 但 inferred=false，已按推断日历处理".to_string());
        }
        let inferred = file.source == "inferred_kline" || file.inferred;

        let mut open_days = BTreeSet::new();
        let mut duplicates = 0usize;
        let mut out_of_order = 0usize;
        let mut previous: Option<NaiveDate> = None;
        for raw in &file.open_days {
            let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                .map_err(|_| format!("open_days 含非法日期 {raw:?}"))?;
            if date.year() != file.year {
                return Err(format!("open_days 日期越界：{date} 不属于 {}", file.year));
            }
            if matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
                unreliable = true;
                issues.push(format!("open_days 含周末日期 {date}，已忽略"));
                continue;
            }
            if !open_days.insert(date) {
                duplicates += 1;
            }
            if let Some(prev) = previous {
                if date < prev {
                    out_of_order += 1;
                }
            }
            previous = Some(date);
        }
        if open_days.is_empty() {
            return Err("open_days 为空，无法确定交易日".to_string());
        }
        if duplicates > 0 {
            unreliable = true;
            issues.push(format!("open_days 有 {duplicates} 个重复日期，已去重"));
        }
        if out_of_order > 0 {
            unreliable = true;
            issues.push(format!("open_days 未按升序排列（{out_of_order} 处），已排序"));
        }

        let coverage = if inferred {
            let first = open_days.iter().next().copied();
            let last = open_days.iter().next_back().copied();
            match (first, last) {
                (Some(a), Some(b)) => Some((a, b)),
                _ => None,
            }
        } else {
            None
        };

        Ok(Self {
            year: file.year,
            market: file.market,
            source: file.source,
            source_urls: file.source_urls,
            published_at: file.published_at,
            generated_at: file.generated_at,
            inferred,
            unreliable,
            issues,
            mismatch_count: 0,
            note: file.note,
            open_days,
            mismatch_days: BTreeSet::new(),
            coverage,
        })
    }

    pub fn open_days(&self) -> &BTreeSet<NaiveDate> {
        &self.open_days
    }

    fn base_status(&self, date: NaiveDate) -> DayStatus {
        if date.year() != self.year {
            return DayStatus::Unknown;
        }
        if self.inferred {
            let Some((first, last)) = self.coverage else {
                return DayStatus::Unknown;
            };
            if date < first || date > last {
                return DayStatus::Unknown;
            }
        }
        if matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
            DayStatus::Closed
        } else if self.open_days.contains(&date) {
            DayStatus::Trading
        } else {
            DayStatus::Closed
        }
    }

    pub fn day_info(&self, date: NaiveDate) -> DayInfo {
        if date.year() != self.year {
            return DayInfo::unknown(format!(
                "日期 {date} 不属于已加载的 {} 年日历",
                self.year
            ));
        }
        if self.mismatch_days.contains(&date) {
            return DayInfo::unknown(format!(
                "{date} 与指数 K 线交叉校验不一致，不把当日日历当作官方结论"
            ));
        }
        let status = self.base_status(date);
        let mut reasons = Vec::new();
        if self.inferred {
            reasons.push(match self.coverage {
                Some((first, last)) => format!(
                    "inferred_kline 推断日历（仅覆盖 {first} 至 {last}，区间外为 Unknown）"
                ),
                None => "inferred_kline 推断日历（无有效覆盖区间）".to_string(),
            });
            if status == DayStatus::Unknown {
                reasons.push(format!("{date} 超出推断覆盖区间"));
            }
        }
        if self.unreliable {
            let detail = self.issues.join("；");
            reasons.push(if detail.is_empty() {
                "日历不可靠".to_string()
            } else {
                format!("日历不可靠：{detail}")
            });
        }
        DayInfo {
            status,
            reason: if reasons.is_empty() {
                None
            } else {
                Some(reasons.join("；"))
            },
        }
    }

    pub fn is_trading_day(&self, date: NaiveDate) -> DayStatus {
        self.day_info(date).status
    }

    pub fn previous_trading_day(&self, date: NaiveDate) -> Option<NaiveDate> {
        let mut cursor = date.pred_opt()?;
        while cursor.year() == self.year {
            match self.is_trading_day(cursor) {
                DayStatus::Trading => return Some(cursor),
                DayStatus::Closed => cursor = cursor.pred_opt()?,
                DayStatus::Unknown => return None,
            }
        }
        None
    }

    pub fn next_trading_day(&self, date: NaiveDate) -> Option<NaiveDate> {
        let mut cursor = date.succ_opt()?;
        while cursor.year() == self.year {
            match self.is_trading_day(cursor) {
                DayStatus::Trading => return Some(cursor),
                DayStatus::Closed => cursor = cursor.succ_opt()?,
                DayStatus::Unknown => return None,
            }
        }
        None
    }

    /// 用指数 K 线日期列表交叉校验。K 线覆盖区间内的每一天都参与比较；
    /// 覆盖区间取 K 线最早/最晚日期，避免把未抓取的日期误判为休市。
    pub fn cross_check_kline(&mut self, kline_dates: &[NaiveDate]) -> CrossCheckReport {
        let dates: BTreeSet<NaiveDate> = kline_dates
            .iter()
            .filter(|d| d.year() == self.year)
            .copied()
            .collect();
        self.mismatch_days.clear();
        self.mismatch_count = 0;
        self.issues.retain(|s| !s.starts_with("与 K 线交叉校验"));

        let Some(&first) = dates.iter().next() else {
            return CrossCheckReport {
                year: self.year,
                checked: false,
                coverage: None,
                checked_days: 0,
                mismatch_count: 0,
                mismatch_days: Vec::new(),
                unreliable: self.unreliable,
                reason: "K 线日期为空，未执行交叉校验".to_string(),
            };
        };
        let last = *dates.iter().next_back().expect("dates 非空");

        let mut cursor = first;
        let mut checked_days = 0usize;
        loop {
            checked_days += 1;
            let calendar_trading = self.base_status(cursor) == DayStatus::Trading;
            if calendar_trading != dates.contains(&cursor) {
                self.mismatch_days.insert(cursor);
            }
            if cursor >= last {
                break;
            }
            cursor = cursor.succ_opt().expect("cursor 不会越过 NaiveDate 上界");
        }
        self.mismatch_count = self.mismatch_days.len();
        let too_many = self.mismatch_count > KLINE_MISMATCH_LIMIT;
        if too_many {
            self.unreliable = true;
        }

        let reason = if self.mismatch_count == 0 {
            format!(
                "与 K 线交叉校验通过（覆盖 {first} 至 {last}，共 {checked_days} 天）"
            )
        } else {
            let samples = self
                .mismatch_days
                .iter()
                .take(6)
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("、");
            let suffix = if too_many { "；标记 unreliable" } else { "" };
            let reason = format!(
                "与 K 线交叉校验不一致 {} 天（示例：{samples}）{suffix}",
                self.mismatch_count
            );
            self.issues.push(reason.clone());
            reason
        };

        CrossCheckReport {
            year: self.year,
            checked: true,
            coverage: Some((first, last)),
            checked_days,
            mismatch_count: self.mismatch_count,
            mismatch_days: self.mismatch_days.iter().copied().collect(),
            unreliable: self.unreliable,
            reason,
        }
    }
}

/// 多年度日历视图；跨年 previous/next 需要相邻年份都已加载。
#[derive(Clone, Debug, Default)]
pub struct TradingCalendar {
    years: BTreeMap<i32, YearCalendar>,
    load_errors: BTreeMap<i32, String>,
}

impl TradingCalendar {
    pub fn load(root: &Path, year: i32) -> Self {
        Self::load_years(root, [year])
    }

    pub fn load_years<I: IntoIterator<Item = i32>>(root: &Path, years: I) -> Self {
        let mut calendar = Self::default();
        let mut seen = BTreeSet::new();
        for year in years {
            if seen.insert(year) {
                calendar.load_into(root, year);
            }
        }
        calendar
    }

    fn load_into(&mut self, root: &Path, year: i32) {
        match load_year(root, year) {
            Ok(calendar) => {
                self.load_errors.remove(&year);
                self.years.insert(year, calendar);
            }
            Err(e) => {
                self.years.remove(&year);
                self.load_errors.insert(year, e);
            }
        }
    }

    #[allow(dead_code)] // P1.3 API：跨年组合与测试使用。
    pub fn from_year_calendar(calendar: YearCalendar) -> Self {
        let mut out = Self::default();
        out.insert_year(calendar);
        out
    }

    #[allow(dead_code)] // P1.3 API：跨年组合与测试使用。
    pub fn insert_year(&mut self, calendar: YearCalendar) {
        self.load_errors.remove(&calendar.year);
        self.years.insert(calendar.year, calendar);
    }

    #[allow(dead_code)] // P1.3 API：测试与后续健康页读取加载错误。
    pub fn load_error(&self, year: i32) -> Option<&str> {
        self.load_errors.get(&year).map(String::as_str)
    }

    #[allow(dead_code)] // P1.3 API：按年读取已加载日历。
    pub fn year(&self, year: i32) -> Option<&YearCalendar> {
        self.years.get(&year)
    }

    #[allow(dead_code)] // P1.3 API：按年修改/交叉校验。
    pub fn year_mut(&mut self, year: i32) -> Option<&mut YearCalendar> {
        self.years.get_mut(&year)
    }

    fn resolve(&self, date: NaiveDate) -> DayInfo {
        if let Some(calendar) = self.years.get(&date.year()) {
            return calendar.day_info(date);
        }
        if let Some(error) = self.load_errors.get(&date.year()) {
            return DayInfo::unknown(error.clone());
        }
        DayInfo::unknown(format!("未加载 {} 年日历", date.year()))
    }

    pub fn day_info(&self, date: NaiveDate) -> DayInfo {
        self.resolve(date)
    }

    #[allow(dead_code)] // P1.3 API：测试覆盖；生产用 day_info + report_gate。
    pub fn is_trading_day(&self, date: NaiveDate) -> DayStatus {
        self.resolve(date).status
    }

    #[allow(dead_code)] // P1.3 API：跨年 previous 查询（测试覆盖）。
    pub fn previous_trading_day(&self, date: NaiveDate) -> Option<NaiveDate> {
        let mut cursor = date.pred_opt()?;
        for _ in 0..3660 {
            match self.is_trading_day(cursor) {
                DayStatus::Trading => return Some(cursor),
                DayStatus::Closed => cursor = cursor.pred_opt()?,
                DayStatus::Unknown => return None,
            }
        }
        None
    }

    #[allow(dead_code)] // P1.3 API：跨年 next 查询（测试覆盖）。
    pub fn next_trading_day(&self, date: NaiveDate) -> Option<NaiveDate> {
        let mut cursor = date.succ_opt()?;
        for _ in 0..3660 {
            match self.is_trading_day(cursor) {
                DayStatus::Trading => return Some(cursor),
                DayStatus::Closed => cursor = cursor.succ_opt()?,
                DayStatus::Unknown => return None,
            }
        }
        None
    }

    /// 解析内置官方交易日历（目前内置 2026 年），供无磁盘路径的纯计算函数使用。
    pub fn builtin() -> Self {
        let mut cal = Self::default();
        match YearCalendar::parse(BUILTIN_CALENDAR, BUILTIN_YEAR) {
            Ok(year_cal) => cal.insert_year(year_cal),
            Err(e) => {
                cal.load_errors.insert(BUILTIN_YEAR, e);
            }
        }
        cal
    }

    /// 查询 `[start, end]` 区间内的最后一个明确交易日；若区间内任一日期处于日历未覆盖/
    /// 不可靠状态（`DayStatus::Unknown`），立即返回 `None`，绝不在未知年份误判完结。
    pub fn last_trading_day_in_range(&self, start: NaiveDate, end: NaiveDate) -> Option<NaiveDate> {
        if start > end {
            return None;
        }
        let mut cursor = end;
        loop {
            match self.day_info(cursor).status {
                DayStatus::Trading => return Some(cursor),
                DayStatus::Closed => {}
                DayStatus::Unknown => return None,
            }
            if cursor <= start {
                break;
            }
            cursor = cursor.pred_opt()?;
        }
        None
    }

    /// 对每个已加载年份分别交叉校验；返回各年报告。
    #[allow(dead_code)] // P1.3 API：测试覆盖；生产接线待数据健康页。
    pub fn cross_check_kline(&mut self, kline_dates: &[NaiveDate]) -> Vec<CrossCheckReport> {
        let mut reports = Vec::new();
        let years: Vec<i32> = self.years.keys().copied().collect();
        for year in years {
            if let Some(calendar) = self.years.get_mut(&year) {
                reports.push(calendar.cross_check_kline(kline_dates));
            }
        }
        reports
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportGate {
    Generate {
        /// Unknown 日历按工作日兜底时附带的说明。
        note: Option<String>,
    },
    Skip {
        cli_message: String,
        manual_message: String,
    },
}

impl ReportGate {
    #[allow(dead_code)] // P1.3 API：门槛测试与后续 UI 状态展示。
    pub fn is_generate(&self) -> bool {
        matches!(self, Self::Generate { .. })
    }

    pub fn note(&self) -> Option<&str> {
        match self {
            Self::Generate { note } => note.as_deref(),
            Self::Skip { .. } => None,
        }
    }

    pub fn cli_message(&self) -> Option<&str> {
        match self {
            Self::Generate { .. } => None,
            Self::Skip { cli_message, .. } => Some(cli_message),
        }
    }

    pub fn manual_message(&self) -> Option<&str> {
        match self {
            Self::Generate { .. } => None,
            Self::Skip { manual_message, .. } => Some(manual_message),
        }
    }
}

pub fn is_weekend(date: NaiveDate) -> bool {
    matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
}

/// 报告门槛纯函数：Trading 正常生成；Closed 跳过；Unknown 仅工作日兜底。
pub fn report_gate(status: DayStatus, date: NaiveDate) -> ReportGate {
    match status {
        DayStatus::Trading => ReportGate::Generate { note: None },
        DayStatus::Closed => ReportGate::Skip {
            cli_message: "非交易日，跳过".to_string(),
            manual_message: "今天不是交易日，未生成报告".to_string(),
        },
        DayStatus::Unknown if is_weekend(date) => ReportGate::Skip {
            cli_message: "日历未知且为周末，跳过".to_string(),
            manual_message: "日历未知且今天不是工作日，未生成报告".to_string(),
        },
        DayStatus::Unknown => ReportGate::Generate {
            note: Some("日历未知（按工作日尝试生成）".to_string()),
        },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportDecision {
    pub date: NaiveDate,
    pub day: DayInfo,
    pub gate: ReportGate,
}

/// 读日历并给出某日的报告决策；root 可注入，便于测试。
pub fn report_decision(root: &Path, date: NaiveDate) -> ReportDecision {
    let calendar = TradingCalendar::load(root, date.year());
    let mut day = calendar.day_info(date);
    // 标记 unreliable 的日历不直接决定是否生成报告；按 Unknown 走工作日兜底，
    // 避免坏日历静默造成“休市不生成”或“误开市生成”。
    if day.status != DayStatus::Unknown {
        if let Some(year_calendar) = calendar.year(date.year()) {
            if year_calendar.unreliable {
                let detail = year_calendar.issues.join("；");
                day = DayInfo::unknown(if detail.is_empty() {
                    "日历不可靠，按未知处理".to_string()
                } else {
                    format!("日历不可靠（{detail}），按未知处理")
                });
            }
        }
    }
    let mut gate = report_gate(day.status, date);
    if let Some(year_calendar) = calendar.year(date.year()) {
        if year_calendar.inferred {
            if let ReportGate::Generate { note } = &mut gate {
                if note.is_none() {
                    *note = Some("使用 inferred_kline 推断日历（非官方）".to_string());
                }
            }
        }
    }
    if let (ReportGate::Generate { note: Some(note) }, Some(reason)) =
        (&mut gate, day.reason.as_deref())
    {
        *note = format!("{note}：{reason}");
    }
    ReportDecision { date, day, gate }
}

pub fn calendar_dir() -> PathBuf {
    crate::core::store::data_dir().join("calendar")
}

pub fn today_report_decision_in(root: &Path) -> ReportDecision {
    report_decision(root, crate::core::data::now_cst().date_naive())
}

pub fn today_report_decision() -> ReportDecision {
    today_report_decision_in(&calendar_dir())
}

/// 读取某年日历；缺失且为内置年份时，原子写入内置 2026 日历后再返回。
pub fn load_year(root: &Path, year: i32) -> Result<YearCalendar, String> {
    let path = root.join(format!("{year}.json"));
    match std::fs::read_to_string(&path) {
        Ok(text) => YearCalendar::parse(&text, year)
            .map_err(|e| format!("{} 损坏：{e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if year != BUILTIN_YEAR {
                return Err(format!(
                    "缺少 {year} 年日历文件（{}）",
                    path.display()
                ));
            }
            let mut calendar = YearCalendar::parse(BUILTIN_CALENDAR, year)
                .map_err(|e| format!("内置 {year} 日历损坏：{e}"))?;
            if let Err(e) = crate::core::store::write_atomic(&path, BUILTIN_CALENDAR.as_bytes())
            {
                calendar
                    .issues
                    .push(format!("内置日历写入失败：{e:#}"));
            }
            Ok(calendar)
        }
        Err(e) => Err(format!("读取 {} 失败：{e}", path.display())),
    }
}

/// 用已有 K 线日期生成推断日历（只含已知交易日，覆盖区间外为 Unknown）。
/// 无该年份日期时返回 None，不写文件、不编造未来日期。
#[allow(dead_code)] // P1.3 API：测试覆盖；2027+ 有 K 线后再接线。
pub fn inferred_from_kline(
    year: i32,
    kline_dates: &[NaiveDate],
    generated_at: &str,
) -> Option<CalendarFile> {
    let days: BTreeSet<NaiveDate> = kline_dates
        .iter()
        .filter(|d| d.year() == year)
        .copied()
        .filter(|d| !is_weekend(*d))
        .collect();
    if days.is_empty() {
        return None;
    }
    Some(CalendarFile {
        year,
        market: "cn".to_string(),
        source: "inferred_kline".to_string(),
        source_urls: Vec::new(),
        published_at: generated_at.to_string(),
        generated_at: generated_at.to_string(),
        open_days: days.iter().map(ToString::to_string).collect(),
        inferred: true,
        note: Some("仅覆盖已有 K 线日期；覆盖区间之外为 Unknown，不推断未来开市日".to_string()),
    })
}

/// 原子写入推断日历；已有同年文件时不覆盖（避免覆盖官方日历）。
#[allow(dead_code)] // P1.3 API：测试覆盖；2027+ 有 K 线后再接线。
pub fn write_inferred(
    root: &Path,
    year: i32,
    kline_dates: &[NaiveDate],
    generated_at: &str,
) -> Result<Option<PathBuf>, String> {
    let path = root.join(format!("{year}.json"));
    if path.exists() {
        return Ok(None);
    }
    let Some(file) = inferred_from_kline(year, kline_dates, generated_at) else {
        return Ok(None);
    };
    let text = serde_json::to_string_pretty(&file)
        .map_err(|e| format!("推断日历序列化失败：{e}"))?;
    crate::core::store::write_atomic(&path, text.as_bytes())
        .map_err(|e| format!("写入 {} 失败：{e:#}", path.display()))?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(tag: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("trading-calendar-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建日历测试目录");
        dir
    }

    fn date(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").expect("测试日期")
    }

    fn builtin() -> YearCalendar {
        YearCalendar::parse(BUILTIN_CALENDAR, BUILTIN_YEAR).expect("内置 2026 日历必须可解析")
    }

    fn synthetic(year: i32, days: &[&str]) -> YearCalendar {
        let text = json!({
            "year": year,
            "market": "cn",
            "source": "exchange_notice",
            "source_urls": ["https://example.com/notice"],
            "published_at": "2026-01-01",
            "generated_at": "2026-01-01T00:00:00+08:00",
            "open_days": days,
            "inferred": false
        })
        .to_string();
        YearCalendar::parse(&text, year).expect("测试日历可解析")
    }

    fn assert_no_temp_files(dir: &Path) {
        let leftovers: Vec<String> = std::fs::read_dir(dir)
            .expect("读取测试目录")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "不得残留临时文件：{leftovers:?}");
    }

    #[test]
    fn official_2026_calendar_matches_exchange_notice() {
        let root = scratch("official");
        let calendar = load_year(&root, 2026).expect("2026 日历可读取");
        assert!(!calendar.inferred);
        assert_eq!(calendar.source, "exchange_notice");
        assert_eq!(calendar.published_at, "2025-12-22");
        assert!(calendar.source_urls.iter().any(|u| u.contains("c_20251222_10802507")));
        assert_eq!(calendar.open_days().len(), 242);
        assert!(root.join("2026.json").is_file(), "首次运行应写入日历文件");
        assert_no_temp_files(&root);

        let cases = [
            ("2026-01-05", DayStatus::Trading),
            ("2026-01-01", DayStatus::Closed),
            ("2026-01-03", DayStatus::Closed),
            ("2026-02-14", DayStatus::Closed), // 调休补班日，但交易所周末休市
            ("2026-02-17", DayStatus::Closed), // 春节
            ("2026-02-24", DayStatus::Trading),
            ("2026-04-06", DayStatus::Closed), // 清明
            ("2026-05-01", DayStatus::Closed), // 劳动节
            ("2026-06-19", DayStatus::Closed), // 端午
            ("2026-09-25", DayStatus::Closed), // 中秋
            ("2026-10-01", DayStatus::Closed), // 国庆
            ("2026-10-08", DayStatus::Trading),
            ("2026-10-10", DayStatus::Closed), // 调休补班日，但交易所周末休市
        ];
        for (value, expected) in cases {
            assert_eq!(calendar.is_trading_day(date(value)), expected, "{value}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn previous_and_next_cross_month_and_year() {
        let mut book = TradingCalendar::from_year_calendar(builtin());
        assert_eq!(
            book.previous_trading_day(date("2026-05-06")),
            Some(date("2026-04-30")),
            "跨劳动节应回到 4 月最后一个交易日"
        );
        assert_eq!(
            book.next_trading_day(date("2026-04-30")),
            Some(date("2026-05-06"))
        );
        assert_eq!(
            book.previous_trading_day(date("2026-01-05")),
            None,
            "未加载 2025 年时不得猜测跨年交易日"
        );

        book.insert_year(synthetic(2025, &["2025-12-31"]));
        book.insert_year(synthetic(2027, &["2027-01-04"]));
        assert_eq!(
            book.previous_trading_day(date("2026-01-05")),
            Some(date("2025-12-31"))
        );
        assert_eq!(
            book.next_trading_day(date("2026-12-31")),
            Some(date("2027-01-04"))
        );
    }

    #[test]
    fn damaged_json_returns_unknown_without_overwrite() {
        let root = scratch("damaged");
        let path = root.join("2026.json");
        std::fs::write(&path, b"{not-json").unwrap();
        let book = TradingCalendar::load(&root, 2026);
        let info = book.day_info(date("2026-11-25"));
        assert_eq!(info.status, DayStatus::Unknown);
        let reason = info.reason.expect("损坏文件必须给出原因");
        assert!(reason.contains("损坏") || reason.contains("解析"), "{reason}");
        assert_eq!(std::fs::read(&path).unwrap(), b"{not-json");
        assert_no_temp_files(&root);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_dates_are_rejected_or_marked_unreliable() {
        let out_of_year = json!({
            "year": 2026, "market": "cn", "source": "exchange_notice",
            "source_urls": ["https://example.com/notice"],
            "published_at": "2025-12-22", "generated_at": "2026-01-01T00:00:00+08:00",
            "open_days": ["2025-12-31"], "inferred": false
        });
        let err = YearCalendar::parse(&out_of_year.to_string(), 2026).unwrap_err();
        assert!(err.contains("越界"), "{err}");

        let invalid = json!({
            "year": 2026, "market": "cn", "source": "exchange_notice",
            "source_urls": ["https://example.com/notice"],
            "published_at": "2025-12-22", "generated_at": "2026-01-01T00:00:00+08:00",
            "open_days": ["2026-13-01"], "inferred": false
        });
        let err = YearCalendar::parse(&invalid.to_string(), 2026).unwrap_err();
        assert!(err.contains("非法日期"), "{err}");

        let messy = json!({
            "year": 2026, "market": "cn", "source": "exchange_notice",
            "source_urls": ["https://example.com/notice"],
            "published_at": "2025-12-22", "generated_at": "2026-01-01T00:00:00+08:00",
            "open_days": ["2026-01-06", "2026-01-05", "2026-01-06"],
            "inferred": false
        });
        let calendar = YearCalendar::parse(&messy.to_string(), 2026).unwrap();
        assert!(calendar.unreliable);
        assert_eq!(calendar.open_days().len(), 2);
        assert!(calendar.issues.iter().any(|s| s.contains("重复")));
        assert!(calendar.issues.iter().any(|s| s.contains("升序")));
        assert_eq!(calendar.is_trading_day(date("2026-01-05")), DayStatus::Trading);
    }

    #[test]
    fn kline_mismatch_marks_dates_unknown_and_excess_marks_unreliable() {
        let mut calendar = builtin();
        let mut kline: Vec<NaiveDate> = calendar.open_days().iter().copied().collect();
        kline.retain(|d| *d != date("2026-03-02"));
        kline.push(date("2026-02-17"));
        let report = calendar.cross_check_kline(&kline);
        assert!(report.checked);
        assert_eq!(report.mismatch_count, 2, "{}", report.reason);
        assert!(!report.unreliable, "少于阈值不应标记 unreliable");
        assert_eq!(
            calendar.is_trading_day(date("2026-03-02")),
            DayStatus::Unknown
        );
        assert_eq!(
            calendar.is_trading_day(date("2026-02-17")),
            DayStatus::Unknown
        );

        let mut calendar = builtin();
        let mut kline: Vec<NaiveDate> = calendar.open_days().iter().copied().collect();
        for d in ["2026-03-02", "2026-03-03", "2026-03-04", "2026-03-05"] {
            kline.retain(|x| x != &date(d));
        }
        for d in ["2026-02-17", "2026-02-18", "2026-02-19", "2026-02-20"] {
            kline.push(date(d));
        }
        let report = calendar.cross_check_kline(&kline);
        assert_eq!(report.mismatch_count, 8);
        assert!(report.unreliable, "超过阈值必须标记 unreliable");
        assert!(report.reason.contains("unreliable"), "{}", report.reason);
        assert!(calendar.issues.iter().any(|s| s.contains("与 K 线交叉校验")));
    }

    #[test]
    fn inferred_calendar_only_covers_known_dates() {
        let dates = [
            date("2027-01-04"),
            date("2027-01-06"),
            date("2027-01-07"),
        ];
        let file = inferred_from_kline(2027, &dates, "2027-01-07T16:00:00+08:00")
            .expect("有 K 线应生成推断日历");
        assert!(file.inferred);
        assert_eq!(file.source, "inferred_kline");
        let calendar = YearCalendar::parse(&serde_json::to_string(&file).unwrap(), 2027)
            .expect("推断日历可解析");
        assert_eq!(calendar.is_trading_day(date("2027-01-04")), DayStatus::Trading);
        assert_eq!(calendar.is_trading_day(date("2027-01-05")), DayStatus::Closed);
        assert_eq!(calendar.is_trading_day(date("2027-01-08")), DayStatus::Unknown);
        assert_eq!(calendar.is_trading_day(date("2027-01-01")), DayStatus::Unknown);
        assert!(calendar
            .day_info(date("2027-01-04"))
            .reason
            .unwrap()
            .contains("推断"));

        assert!(inferred_from_kline(2027, &[date("2026-11-25")], "2026-11-25").is_none());
        let root = scratch("inferred");
        assert!(write_inferred(&root, 2027, &[], "2027-01-01").unwrap().is_none());
        assert!(!root.join("2027.json").exists());
        let written = write_inferred(&root, 2027, &dates, "2027-01-07T16:00:00+08:00")
            .unwrap()
            .expect("应写入推断日历");
        assert!(written.is_file());
        assert_no_temp_files(&root);
        let inferred_decision = report_decision(&root, date("2027-01-04"));
        assert_eq!(inferred_decision.day.status, DayStatus::Trading);
        assert!(inferred_decision
            .gate
            .note()
            .expect("推断日历生成报告时必须说明来源")
            .contains("inferred_kline"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn report_gate_covers_status_and_weekday() {
        let weekday = date("2026-11-23");
        let weekend = date("2026-11-28");

        assert_eq!(
            report_gate(DayStatus::Trading, weekday),
            ReportGate::Generate { note: None }
        );
        assert_eq!(
            report_gate(DayStatus::Trading, weekend),
            ReportGate::Generate { note: None }
        );

        let closed = report_gate(DayStatus::Closed, weekday);
        assert_eq!(closed.cli_message(), Some("非交易日，跳过"));
        assert_eq!(closed.manual_message(), Some("今天不是交易日，未生成报告"));

        let unknown_weekday = report_gate(DayStatus::Unknown, weekday);
        assert!(unknown_weekday.is_generate());
        assert_eq!(
            unknown_weekday.note(),
            Some("日历未知（按工作日尝试生成）")
        );

        let unknown_weekend = report_gate(DayStatus::Unknown, weekend);
        assert!(!unknown_weekend.is_generate());
        assert_eq!(unknown_weekend.cli_message(), Some("日历未知且为周末，跳过"));
        assert_eq!(
            unknown_weekend.manual_message(),
            Some("日历未知且今天不是工作日，未生成报告")
        );
    }

    #[test]
    fn report_decision_skips_closed_day_and_falls_back_on_unknown_weekday() {
        let root = scratch("decision");
        let decision = report_decision(&root, date("2026-10-01"));
        assert_eq!(decision.date, date("2026-10-01"));
        assert_eq!(decision.day.status, DayStatus::Closed);
        assert_eq!(decision.gate.manual_message(), Some("今天不是交易日，未生成报告"));

        let unknown = report_decision(&root, date("2027-01-05"));
        assert_eq!(unknown.date, date("2027-01-05"));
        assert_eq!(unknown.day.status, DayStatus::Unknown);
        assert!(unknown.gate.is_generate());
        let note = unknown.gate.note().expect("Unknown 工作日应有说明");
        assert!(note.contains("日历未知"), "{note}");
        assert!(note.contains("缺少 2027 年日历"), "{note}");
        let _ = std::fs::remove_dir_all(&root);

        let unreliable_root = scratch("decision-unreliable");
        let messy = json!({
            "year": 2026, "market": "cn", "source": "exchange_notice",
            "source_urls": ["https://example.com/notice"],
            "published_at": "2025-12-22", "generated_at": "2026-01-01T00:00:00+08:00",
            "open_days": ["2026-11-24", "2026-11-24"],
            "inferred": false
        });
        std::fs::write(
            unreliable_root.join("2026.json"),
            serde_json::to_vec(&messy).unwrap(),
        )
        .unwrap();
        let unreliable = report_decision(&unreliable_root, date("2026-11-25"));
        assert_eq!(unreliable.day.status, DayStatus::Unknown);
        assert!(unreliable.gate.is_generate());
        assert!(unreliable
            .gate
            .note()
            .expect("不可靠日历应带说明")
            .contains("日历不可靠"));
        let _ = std::fs::remove_dir_all(&unreliable_root);
    }

    fn report_decision_at_utc(root: &Path, now_utc: chrono::DateTime<chrono::Utc>) -> ReportDecision {
        let cst_date = now_utc
            .with_timezone(&crate::core::data::cst_offset())
            .date_naive();
        report_decision(root, cst_date)
    }

    #[test]
    fn today_report_decision_uses_cst_date() {
        let root = scratch("cst-date");
        let decision = today_report_decision_in(&root);
        assert_eq!(decision.date, crate::core::data::now_cst().date_naive());

        let before_cst_midnight = chrono::DateTime::parse_from_rfc3339("2026-09-30T15:30:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let after_cst_midnight = chrono::DateTime::parse_from_rfc3339("2026-09-30T16:30:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let sep30 = report_decision_at_utc(&root, before_cst_midnight);
        assert_eq!(sep30.date, date("2026-09-30"));
        assert_eq!(sep30.day.status, DayStatus::Trading);

        let oct01 = report_decision_at_utc(&root, after_cst_midnight);
        assert_eq!(oct01.date, date("2026-10-01"));
        assert_eq!(oct01.day.status, DayStatus::Closed);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn last_trading_day_in_range_handles_weeks_months_and_unknown_years() {
        let cal = TradingCalendar::builtin();
        assert_eq!(
            cal.last_trading_day_in_range(date("2026-11-30"), date("2026-12-06")),
            Some(date("2026-12-04"))
        );
        assert_eq!(
            cal.last_trading_day_in_range(date("2026-12-01"), date("2026-12-31")),
            Some(date("2026-12-31"))
        );
        assert_eq!(
            cal.last_trading_day_in_range(date("2026-10-01"), date("2026-10-31")),
            Some(date("2026-10-30"))
        );
        assert_eq!(
            cal.last_trading_day_in_range(date("2019-12-01"), date("2019-12-31")),
            None
        );
    }

    /// B-29 本机验收：走真实日历文件持久化/加载入口（内置 2026 日历落盘到隔离目录），
    /// 再用生产 K 线日期集合驱动交叉校验，缺交易日/多出休市日都必须显式报告。
    #[test]
    fn persisted_calendar_cross_check_reports_missing_and_extra_kline_days() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("calendar-crosscheck-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let loaded = load_year(&root, 2026).expect("builtin 2026 calendar must load into isolated dir");
        assert!(root.join("2026.json").is_file(), "loaded calendar must be persisted as real file");
        assert_eq!(loaded.year, 2026);
        let mut kline: Vec<NaiveDate> = loaded.open_days().iter().copied().collect();
        // 缺一个应有交易日 + 多一个休市日（内置日历中 2026-02-17 为休市）。
        kline.retain(|d| *d != date("2026-03-02"));
        kline.push(date("2026-02-17"));
        let mut calendar = TradingCalendar::load_years(&root, [2026]);
        let reports = calendar.cross_check_kline(&kline);
        assert_eq!(reports.len(), 1);
        let report = &reports[0];
        assert!(report.checked, "{}", report.reason);
        assert_eq!(report.mismatch_count, 2, "{}", report.reason);
        assert!(report.reason.contains("2026-03-02"), "{}", report.reason);
        assert!(report.reason.contains("2026-02-17"), "{}", report.reason);
        assert_eq!(calendar.is_trading_day(date("2026-03-02")), DayStatus::Unknown);
        assert_eq!(calendar.is_trading_day(date("2026-02-17")), DayStatus::Unknown);
    }
}
