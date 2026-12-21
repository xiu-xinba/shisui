//! NYSE / Nasdaq 官方美股交易日历与美东时区（`America/New_York`）时钟。
//!
//! 规则来源：NYSE Rule 7.2（常规法定节假日与周末调休）及美国联邦夏令时规则（Energy Policy Act of 2005，
//! 2007 年起：3 月第二个周日 02:00 EST → EDT，11 月第一个周日 02:00 EDT → EST）。
//!
//! 关键边界：
//! - 常规 10 个年度休市日：元旦、马丁·路德·金纪念日、总统日、耶稣受难日（Good Friday）、阵亡将士纪念日、
//!   六月节（2022 年起）、独立日、劳工节、感恩节、圣诞节；
//! - 周末调休规则：周六休市顺延至前一日周五、周日休市顺延至次日周一；
//!   **NYSE Rule 7.2 特例**：元旦（1 月 1 日）落在周六时，前一日 12 月 31 日（周五）因属年末会计期末**照常开市**；
//! - 历史已知临时休市（如 2025-01-09 前总统吉米·卡特全国哀悼日、2018-12-05 老布什全国哀悼日）显式内置；
//!   未来突发性临时休市无法预知，需在口径说明中显式披露。

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Timelike, Utc, Weekday};
use serde::{Deserialize, Serialize};

pub const US_CALENDAR_SOURCE: &str = "nyse_rule_7_2_builtin";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMarketClock {
    /// 美东当前日期（`YYYY-MM-DD`）。
    pub et_date: String,
    /// 美东当前时刻（`HH:MM`）。
    pub et_time: String,
    /// 美东时区缩写（`EST` 或 `EDT`）。
    pub et_offset: String,
    /// 美东今日是否为 NYSE 常规交易日。
    pub is_trading_day: bool,
    /// 若今日休市且为官方节假日/临时哀悼日，返回英文节假日名称。
    pub holiday_name: Option<String>,
    /// 若今日为 NYSE 13:00 ET 提前收盘日，返回说明。
    pub early_close_name: Option<String>,
    /// 盘次状态：`pre_market` / `intraday_or_settling` / `after_close` / `closed`。
    pub session_status: String,
    /// 应当已可获得的最新美东完整收盘交易日（`YYYY-MM-DD`）。
    pub target_trade_date: String,
    /// 日历来源标识。
    pub calendar_source: String,
}

/// 第 `n`（1-based）个指定星期几所在日期（例如 1 月第 3 个周一）。
fn nth_weekday_of_month(year: i32, month: u32, weekday: Weekday, n: u32) -> NaiveDate {
    let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid first of month");
    let first_num = first.weekday().num_days_from_monday();
    let target_num = weekday.num_days_from_monday();
    let delta = (target_num + 7 - first_num) % 7;
    first + Duration::days(delta as i64 + ((n - 1) * 7) as i64)
}

/// 指定月份最后一个指定星期几（例如 5 月最后一个周一 Memorial Day）。
fn last_weekday_of_month(year: i32, month: u32, weekday: Weekday) -> NaiveDate {
    let next_month_first = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1).expect("valid next year")
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1).expect("valid next month")
    };
    let last = next_month_first - Duration::days(1);
    let last_num = last.weekday().num_days_from_monday();
    let target_num = weekday.num_days_from_monday();
    let back = (last_num + 7 - target_num) % 7;
    last - Duration::days(back as i64)
}

/// Meeus / Jones / Butcher 格里历复活节（Easter Sunday）算法，适用于所有格里历年份（1583+）。
pub fn gregorian_easter_sunday(year: i32) -> NaiveDate {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = ((h + l - 7 * m + 114) / 31) as u32;
    let day = (((h + l - 7 * m + 114) % 31) + 1) as u32;
    NaiveDate::from_ymd_opt(year, month, day).expect("valid easter date")
}

/// 固定日期节假日的 NYSE 周末调休（周六→前周五，周日→次周一）。
fn observed_fixed_holiday(date: NaiveDate) -> NaiveDate {
    match date.weekday() {
        Weekday::Sat => date - Duration::days(1),
        Weekday::Sun => date + Duration::days(1),
        _ => date,
    }
}

/// 判断给定美东日期是否为 NYSE/Nasdaq 官方休市节假日（不含普通周末）。
pub fn nyse_holiday_name(date: NaiveDate) -> Option<&'static str> {
    let y = date.year();

    // 历史已知临时全国哀悼日 / 特殊休市
    if date == NaiveDate::from_ymd_opt(2025, 1, 9).unwrap() {
        return Some("National Day of Mourning (Jimmy Carter)");
    }
    if date == NaiveDate::from_ymd_opt(2018, 12, 5).unwrap() {
        return Some("National Day of Mourning (George H.W. Bush)");
    }

    // 1. New Year's Day（NYSE Rule 7.2：周六不向 12 月 31 日调休；周日顺延至周一 1 月 2 日）
    let nyd = NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
    let nyd_observed = match nyd.weekday() {
        Weekday::Sun => Some(NaiveDate::from_ymd_opt(y, 1, 2).unwrap()),
        Weekday::Sat => None,
        _ => Some(nyd),
    };
    if nyd_observed == Some(date) {
        return Some("New Year's Day");
    }

    // 2. Martin Luther King, Jr. Day（1 月第 3 个周一，1998 年起 NYSE 休市）
    if y >= 1998 && date == nth_weekday_of_month(y, 1, Weekday::Mon, 3) {
        return Some("Martin Luther King, Jr. Day");
    }

    // 3. Washington's Birthday / Presidents' Day（2 月第 3 个周一）
    if date == nth_weekday_of_month(y, 2, Weekday::Mon, 3) {
        return Some("Washington's Birthday");
    }

    // 4. Good Friday（复活节前周五）
    if date == gregorian_easter_sunday(y) - Duration::days(2) {
        return Some("Good Friday");
    }

    // 5. Memorial Day（5 月最后一个周一）
    if date == last_weekday_of_month(y, 5, Weekday::Mon) {
        return Some("Memorial Day");
    }

    // 6. Juneteenth National Independence Day（2022 年起，6 月 19 日调休）
    if y >= 2022 && date == observed_fixed_holiday(NaiveDate::from_ymd_opt(y, 6, 19).unwrap()) {
        return Some("Juneteenth National Independence Day");
    }

    // 7. Independence Day（7 月 4 日调休）
    if date == observed_fixed_holiday(NaiveDate::from_ymd_opt(y, 7, 4).unwrap()) {
        return Some("Independence Day");
    }

    // 8. Labor Day（9 月第 1 个周一）
    if date == nth_weekday_of_month(y, 9, Weekday::Mon, 1) {
        return Some("Labor Day");
    }

    // 9. Thanksgiving Day（11 月第 4 个周四）
    if date == nth_weekday_of_month(y, 11, Weekday::Thu, 4) {
        return Some("Thanksgiving Day");
    }

    // 10. Christmas Day（12 月 25 日调休）
    if date == observed_fixed_holiday(NaiveDate::from_ymd_opt(y, 12, 25).unwrap()) {
        return Some("Christmas Day");
    }

    None
}

/// 判断给定美东日期是否为 NYSE 常规交易日（周一至周五且非官方休市日）。
pub fn is_nyse_trading_day(date: NaiveDate) -> bool {
    !matches!(date.weekday(), Weekday::Sat | Weekday::Sun) && nyse_holiday_name(date).is_none()
}

/// 判断给定美东日期是否为 NYSE 13:00 ET 提前收盘日（独立日前一日、感恩节次日、平安夜，若当日为交易日）。
pub fn nyse_early_close_name(date: NaiveDate) -> Option<&'static str> {
    if !is_nyse_trading_day(date) {
        return None;
    }
    let y = date.year();
    if date == NaiveDate::from_ymd_opt(y, 7, 3).unwrap() {
        return Some("Day Before Independence Day (13:00 ET Early Close)");
    }
    let thanksgiving = nth_weekday_of_month(y, 11, Weekday::Thu, 4);
    if date == thanksgiving + Duration::days(1) {
        return Some("Day After Thanksgiving (13:00 ET Early Close)");
    }
    if date == NaiveDate::from_ymd_opt(y, 12, 24).unwrap() {
        return Some("Christmas Eve (13:00 ET Early Close)");
    }
    None
}

/// 严格早于 `date` 的最近一个 NYSE 交易日。
pub fn prev_nyse_trading_day(date: NaiveDate) -> NaiveDate {
    let mut cur = date - Duration::days(1);
    while !is_nyse_trading_day(cur) {
        cur -= Duration::days(1);
    }
    cur
}

/// 不晚于 `date` 的最近一个 NYSE 交易日。
#[allow(dead_code)]
pub fn latest_nyse_trading_day_on_or_before(date: NaiveDate) -> NaiveDate {
    let mut cur = date;
    while !is_nyse_trading_day(cur) {
        cur -= Duration::days(1);
    }
    cur
}

/// 计算 `(from, to]` 区间内经过的 NYSE 交易日数量（`from >= to` 返回 0）。
/// 用于精确评估海外指数或美债曲线相对目标美东交易日滞后了几个交易日，不受周末与美股长假干扰。
pub fn nyse_trading_days_between(from: NaiveDate, to: NaiveDate) -> usize {
    if from >= to {
        return 0;
    }
    let mut count = 0usize;
    let mut cur = from + Duration::days(1);
    while cur <= to {
        if is_nyse_trading_day(cur) {
            count += 1;
        }
        cur += Duration::days(1);
    }
    count
}

/// 判断给定 UTC 时刻是否处于美国东部夏令时（EDT, UTC-4）。
/// 规则（2007 年起）：3 月第 2 个周日 07:00 UTC 起至 11 月第 1 个周日 06:00 UTC 止。
pub fn is_us_eastern_dst(utc: DateTime<Utc>) -> bool {
    let y = utc.year();
    let dst_start_date = nth_weekday_of_month(y, 3, Weekday::Sun, 2);
    let dst_end_date = nth_weekday_of_month(y, 11, Weekday::Sun, 1);
    let dst_start_utc = dst_start_date
        .and_hms_opt(7, 0, 0)
        .unwrap()
        .and_utc();
    let dst_end_utc = dst_end_date
        .and_hms_opt(6, 0, 0)
        .unwrap()
        .and_utc();
    utc >= dst_start_utc && utc < dst_end_utc
}

/// 将 UTC 时刻精确转换为美东日期、时刻与夏令时标记（`true = EDT UTC-4`, `false = EST UTC-5`）。
pub fn utc_to_eastern(utc: DateTime<Utc>) -> (NaiveDate, NaiveTime, bool) {
    let is_edt = is_us_eastern_dst(utc);
    let offset_hours = if is_edt { -4 } else { -5 };
    let et = utc + Duration::hours(offset_hours);
    (et.date_naive(), et.time(), is_edt)
}

/// 生成美东时钟与目标交易日状态。
/// 常规交易日 16:30 ET 后（提前收盘日 13:30 ET 后）认为当日收盘数据应已结算，目标交易日推进到当日；
/// 否则目标交易日为上一 NYSE 交易日。
pub fn us_market_clock(utc: DateTime<Utc>) -> UsMarketClock {
    let (et_date, et_time, is_edt) = utc_to_eastern(utc);
    let holiday_name = nyse_holiday_name(et_date).map(str::to_string);
    let is_trading_day = is_nyse_trading_day(et_date);
    let early_close_name = nyse_early_close_name(et_date).map(str::to_string);

    let settle_cutoff = if early_close_name.is_some() {
        NaiveTime::from_hms_opt(13, 30, 0).unwrap()
    } else {
        NaiveTime::from_hms_opt(16, 30, 0).unwrap()
    };
    let open_time = NaiveTime::from_hms_opt(9, 30, 0).unwrap();

    let (session_status, target_date) = if !is_trading_day {
        ("closed", prev_nyse_trading_day(et_date))
    } else if et_time >= settle_cutoff {
        ("after_close", et_date)
    } else if et_time >= open_time {
        ("intraday_or_settling", prev_nyse_trading_day(et_date))
    } else {
        ("pre_market", prev_nyse_trading_day(et_date))
    };

    UsMarketClock {
        et_date: et_date.format("%Y-%m-%d").to_string(),
        et_time: format!("{:02}:{:02}", et_time.hour(), et_time.minute()),
        et_offset: if is_edt { "EDT" } else { "EST" }.to_string(),
        is_trading_day,
        holiday_name,
        early_close_name,
        session_status: session_status.to_string(),
        target_trade_date: target_date.format("%Y-%m-%d").to_string(),
        calendar_source: US_CALENDAR_SOURCE.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn verifies_all_ten_2026_official_nyse_holidays_and_251_trading_days() {
        let expected = vec![
            (ymd(2026, 1, 1), "New Year's Day"),
            (ymd(2026, 1, 19), "Martin Luther King, Jr. Day"),
            (ymd(2026, 2, 16), "Washington's Birthday"),
            (ymd(2026, 4, 3), "Good Friday"),
            (ymd(2026, 5, 25), "Memorial Day"),
            (ymd(2026, 6, 19), "Juneteenth National Independence Day"),
            (ymd(2026, 7, 3), "Independence Day"), // Jul 4 2026 is Saturday -> observed Friday Jul 3
            (ymd(2026, 9, 7), "Labor Day"),
            (ymd(2026, 11, 26), "Thanksgiving Day"),
            (ymd(2026, 12, 25), "Christmas Day"),
        ];
        for (date, name) in &expected {
            assert_eq!(nyse_holiday_name(*date), Some(*name), "2026 holiday mismatch on {date}");
            assert!(!is_nyse_trading_day(*date));
        }

        let mut trading_days = 0usize;
        let mut holidays = 0usize;
        let mut cur = ymd(2026, 1, 1);
        while cur.year() == 2026 {
            if is_nyse_trading_day(cur) {
                trading_days += 1;
            } else if !matches!(cur.weekday(), Weekday::Sat | Weekday::Sun) {
                holidays += 1;
            }
            cur += Duration::days(1);
        }
        assert_eq!(holidays, 10);
        assert_eq!(trading_days, 251);
        // 2026-07-03 is observed Independence Day (closed), so it must NOT be reported as early close.
        assert_eq!(nyse_early_close_name(ymd(2026, 7, 3)), None);
        assert!(nyse_early_close_name(ymd(2026, 11, 27)).is_some());
        assert!(nyse_early_close_name(ymd(2026, 12, 24)).is_some());
    }

    #[test]
    fn enforces_nyse_rule_7_2_new_years_saturday_exception_and_carter_mourning() {
        // 2022-01-01 and 2028-01-01 fall on Saturday: prior Dec 31 Friday MUST stay open!
        assert!(is_nyse_trading_day(ymd(2021, 12, 31)));
        assert!(is_nyse_trading_day(ymd(2027, 12, 31)));
        // 2023-01-01 falls on Sunday -> Monday 2023-01-02 observed closed.
        assert_eq!(nyse_holiday_name(ymd(2023, 1, 2)), Some("New Year's Day"));
        assert!(!is_nyse_trading_day(ymd(2023, 1, 2)));
        // 2025-01-09 Jimmy Carter National Day of Mourning closed.
        assert!(!is_nyse_trading_day(ymd(2025, 1, 9)));
        assert!(nyse_holiday_name(ymd(2025, 1, 9)).unwrap().contains("Jimmy Carter"));
    }

    #[test]
    fn dst_transitions_and_target_trade_date_work_across_est_and_edt() {
        // 2026-03-08 06:59 UTC -> 01:59 EST (not DST); 07:00 UTC -> 03:00 EDT (DST)
        let before_spring = ymd(2026, 3, 8).and_hms_opt(6, 59, 0).unwrap().and_utc();
        let at_spring = ymd(2026, 3, 8).and_hms_opt(7, 0, 0).unwrap().and_utc();
        assert!(!is_us_eastern_dst(before_spring));
        assert!(is_us_eastern_dst(at_spring));

        // 2026-11-01 05:59 UTC -> 01:59 EDT (DST); 06:00 UTC -> 01:00 EST (not DST)
        let before_fall = ymd(2026, 11, 1).and_hms_opt(5, 59, 0).unwrap().and_utc();
        let at_fall = ymd(2026, 11, 1).and_hms_opt(6, 0, 0).unwrap().and_utc();
        assert!(is_us_eastern_dst(before_fall));
        assert!(!is_us_eastern_dst(at_fall));

        // 2026-12-21 21:15 UTC = 16:15 EST (settling) -> target is previous trading day 2026-12-18 (Friday)
        let settling = ymd(2026, 12, 21).and_hms_opt(21, 15, 0).unwrap().and_utc();
        let clk1 = us_market_clock(settling);
        assert_eq!(clk1.et_offset, "EST");
        assert_eq!(clk1.session_status, "intraday_or_settling");
        assert_eq!(clk1.target_trade_date, "2026-12-18");

        // 2026-12-21 21:35 UTC = 16:35 EST (after close) -> target is 2026-12-21
        let after = ymd(2026, 12, 21).and_hms_opt(21, 35, 0).unwrap().and_utc();
        let clk2 = us_market_clock(after);
        assert_eq!(clk2.session_status, "after_close");
        assert_eq!(clk2.target_trade_date, "2026-12-21");

        // 2026-07-03 (Independence Day Observed) -> closed, target is 2026-07-02
        let july3 = ymd(2026, 7, 3).and_hms_opt(18, 0, 0).unwrap().and_utc();
        let clk3 = us_market_clock(july3);
        assert_eq!(clk3.et_offset, "EDT");
        assert!(!clk3.is_trading_day);
        assert_eq!(clk3.holiday_name.as_deref(), Some("Independence Day"));
        assert_eq!(clk3.target_trade_date, "2026-07-02");
    }

    #[test]
    fn trading_days_between_skips_weekends_and_nyse_holidays() {
        // 2026-07-02 (Thu) -> 2026-07-06 (Mon): Jul 3 is observed Independence Day, Jul 4-5 weekend => only 1 trading day (Jul 6)
        assert_eq!(nyse_trading_days_between(ymd(2026, 7, 2), ymd(2026, 7, 6)), 1);
        // 2026-12-18 (Fri) -> 2026-12-21 (Mon) => 1 trading day
        assert_eq!(nyse_trading_days_between(ymd(2026, 12, 18), ymd(2026, 12, 21)), 1);
        // Same day or future => 0
        assert_eq!(nyse_trading_days_between(ymd(2026, 12, 21), ymd(2026, 12, 21)), 0);
        assert_eq!(latest_nyse_trading_day_on_or_before(ymd(2026, 7, 5)), ymd(2026, 7, 2));
    }
}
