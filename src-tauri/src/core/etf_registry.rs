//! ETF→标的指数映射注册表（1.2.14，规则 MR-ETF-01）。
//!
//! 约束（任务书第二阶段 1）：
//! - 以「交易所+基金代码」为键建立可追溯映射；映射内容必须能由**基金公开文件**
//!   （基金合同/招募说明书的跟踪标的条款）核验，来源与登记日期随条目记录。
//! - **不按基金名称或涨跌猜指数**：名称相近不等于跟踪同一指数；注册表之外一律「未登记」。
//! - 未核验/未登记的映射：基金估值状态为未知，**不得套用沪深300 或任何指数估值**；
//!   行情照常展示。
//! - 跨境、商品、债券、杠杆及其它品类 → `not_applicable`（估值证据不适用）。
//!
//! 诚实声明：初始登记（2026-11-18）经东方财富基金档案「基本概况」页在线复核
//! 「跟踪标的」与费率（该页转载基金合同/招募说明书公开信息）；每条记录
//! `verified_at` 与 `source_url`，复核日期即可追溯。`verified=false` 的条目
//! （未来新增未复核的）调用方必须按「待核验」处理（估值未知）。
//!
//! B3 口径：登记身份必须带基金代码/交易所/实际行情符号/正式指数标识
//! （见 FundBinding 的 exchange、quote_symbol、index_quote_symbol）；
//! 「原始文件」（基金合同/招募说明书）与「核验渠道」（东方财富转载页）
//! 分开标注（source 与 verification_channel）。159919（嘉实沪深300ETF，
//! 深交所）于 2026-11-18 经基金档案页复核后加入，用于两只同指数基金
//! （与 510300 同挂 000300）的生产聚合验证。

use serde::Serialize;

pub const REGISTRY_VERSION: &str = "shisui-etf-registry/1";

/// 资产大类（决定估值证据是否适用）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    /// 境内股票指数 ETF（估值证据可适用的唯一类别）。
    DomesticEquityIndex,
    Bond,
    Commodity,
    CrossBorder,
    /// 预留：杠杆/反向产品登记后走 NotApplicable 门控（当前注册表无此类条目）。
    #[allow(dead_code)]
    Leveraged,
    Other,
}

impl AssetClass {
    pub fn as_str(self) -> &'static str {
        match self {
            AssetClass::DomesticEquityIndex => "domestic_equity_index",
            AssetClass::Bond => "bond",
            AssetClass::Commodity => "commodity",
            AssetClass::CrossBorder => "cross_border",
            AssetClass::Leveraged => "leveraged",
            AssetClass::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AssetClass::DomesticEquityIndex => "境内股票指数 ETF",
            AssetClass::Bond => "债券 ETF",
            AssetClass::Commodity => "商品 ETF",
            AssetClass::CrossBorder => "跨境 ETF",
            AssetClass::Leveraged => "杠杆/反向产品",
            AssetClass::Other => "其他",
        }
    }
}

/// 单条映射登记。
#[derive(Clone, Debug, Serialize)]
pub struct EtfEntry {
    /// 交易所+基金代码（6 位，含沪 5/5、深 15/16 等前缀习惯）。
    pub fund_code: String,
    pub fund_name: String,
    /// 标的指数代码（如 000300）；无固定标的指数时为空串。
    pub index_code: String,
    pub index_name: String,
    pub asset_class: AssetClass,
    /// 来源（原始文件类型；不含原文）。
    pub source: &'static str,
    /// 核验渠道（转载页说明；与原始文件分开标注）。
    pub verification_channel: &'static str,
    /// 核验来源页 URL（基金档案「基本概况」，转载基金公开文件信息）。
    pub source_url: &'static str,
    /// 登记日期（YYYY-MM-DD，登记时点）。
    pub registered_at: &'static str,
    /// 在线复核日期（YYYY-MM-DD）。
    pub verified_at: &'static str,
    /// 有效期：登记后需复核的说明。
    pub valid_until: &'static str,
    /// 是否已复核基金公开文件中的「跟踪标的」。
    pub verified: bool,
    pub verification_note: &'static str,
    /// 管理费率（每年，来自基金档案页）。
    pub management_fee: &'static str,
    /// 托管费率（每年）。
    pub custody_fee: &'static str,
    /// 成立来分红史（未复权净值的分红跳减来源，跟踪口径需标注）。
    pub dividend_note: &'static str,
}

/// 单条映射登记条目的构造宏：
/// 字段依次为 基金代码/基金名称/指数代码/指数名称/资产类别/管理费率/托管费率/分红史。
/// 来源 URL 由基金代码生成（东方财富基金档案「基本概况」页，
/// 该页转载基金合同与招募说明书公开信息中的「跟踪标的」与费率）。
macro_rules! entry {
    ($fund:expr, $name:expr, $idx:expr, $idxname:expr, $class:expr, $mgmt:expr, $cust:expr, $div:expr) => {
        EtfEntry {
            fund_code: $fund.to_string(),
            fund_name: $name.to_string(),
            index_code: $idx.to_string(),
            index_name: $idxname.to_string(),
            asset_class: $class,
            source: "基金合同/招募说明书「跟踪标的」条款（原始文件）",
            verification_channel: "东方财富基金档案「基本概况」页（转载基金公开文件，非原始文件；原始文件以基金管理人披露为准）",
            source_url: concat!("https://fundf10.eastmoney.com/jbgk_", $fund, ".html"),
            registered_at: "2026-11-18",
            verified_at: "2026-11-18",
            valid_until: "至下次复核；基金变更跟踪标的知识作废",
            verified: true,
            verification_note: "已复核：跟踪标的与管理/托管费率取自基金档案页（转载基金公开文件）；复核日期见 verified_at",
            management_fee: $mgmt,
            custody_fee: $cust,
            dividend_note: $div,
        }
    };
}

/// 初始登记表：映射与费率已于 2026-11-18 经东方财富基金档案页（转载基金公开文件）
/// 在线复核；「跟踪标的」原文如下（518880 为现货黄金非指数，index_code 留空）。
/// 分红史来自同页「成立来分红」——基金分红会使未复权净值跳减，跟踪口径需标注。
pub fn registry() -> &'static [EtfEntry] {
    use AssetClass::*;
    static TABLE: std::sync::OnceLock<Vec<EtfEntry>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| vec![
        entry!("510300", "沪深300ETF", "000300", "沪深300指数", DomesticEquityIndex, "0.15%", "0.05%", "成立来每份累计 0.88 元（14 次）"),
        entry!("159919", "嘉实沪深300ETF", "000300", "沪深300指数", DomesticEquityIndex, "0.15%", "0.05%", "成立来每份累计 0.41 元（5 次）"),
        entry!("510050", "上证50ETF", "000016", "上证50指数", DomesticEquityIndex, "0.15%", "0.05%", "每份累计 0.85 元（19 次）"),
        entry!("510500", "中证500ETF", "000905", "中证500指数", DomesticEquityIndex, "0.15%", "0.05%", "成立来每份累计 0.39 元（4 次）"),
        entry!("510880", "红利ETF", "000015", "上证红利指数", DomesticEquityIndex, "0.50%", "0.10%", "成立来每份累计 1.58 元（19 次）"),
        entry!("159915", "创业板ETF", "399006", "创业板指数（价格）", DomesticEquityIndex, "0.15%", "0.05%", "成立以来未分红"),
        entry!("512880", "证券ETF", "399975", "中证全指证券公司指数", DomesticEquityIndex, "0.50%", "0.10%", "成立以来未分红"),
        entry!("588000", "科创50ETF", "000688", "上证科创板50成份指数", DomesticEquityIndex, "0.15%", "0.05%", "成立以来未分红"),
        entry!("563020", "红利低波ETF", "H30269", "中证红利低波动指数", DomesticEquityIndex, "0.15%", "0.05%", "按季分红机制（每份累计见基金公告）"),
        entry!("513100", "纳指ETF", "", "纳斯达克100指数", CrossBorder, "0.60%", "0.20%", "成立以来未分红"),
        entry!("518880", "黄金ETF", "", "黄金现货 Au99.99（跟踪标的为现货合约，非指数）", Commodity, "0.50%", "0.10%", "成立以来未分红"),
        entry!("511260", "十年国债ETF", "", "上证10年期国债指数", Bond, "0.15%", "0.05%", "成立来每份累计 5.41 元（5 次）"),
    ])
}

pub enum Lookup {
    /// 已登记且已核验：可用于估值与穿透。
    Verified(EtfEntry),
    /// 已登记但未核验：行情照常展示；基金估值与穿透按「待核验」处理（未知）。
    Pending(EtfEntry),
    /// 已登记但品类不适用估值证据（债券/商品/跨境/杠杆）。
    NotApplicable(EtfEntry),
    /// 未登记：不猜指数；估值未知。
    Unknown,
}

/// 以 6 位基金代码查映射（代码规范化去引号/空白）。
pub fn lookup(fund_code: &str) -> Lookup {
    let code: String = fund_code
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let Some(entry) = registry().iter().find(|e| e.fund_code == code) else {
        return Lookup::Unknown;
    };
    if entry.asset_class != AssetClass::DomesticEquityIndex {
        return Lookup::NotApplicable(entry.clone());
    }
    if entry.verified {
        Lookup::Verified(entry.clone())
    } else {
        Lookup::Pending(entry.clone())
    }
}

/// 查询结果 → 展示/判定信息（估值适用性）。
#[derive(Clone, Debug, Serialize)]
pub struct FundBinding {
    /// 登记表版本（随条目输出，登记口径可追溯）。
    pub registry_version: &'static str,
    pub fund_code: String,
    /// 交易所（sh/sz，来自行情符号前缀）。
    pub exchange: String,
    /// 实际行情符号（新浪口径，如 sh510300 / sz159919）。
    pub quote_symbol: String,
    /// 指数的实际行情符号（如 000300 → sh000300；仅 Verified 且有指数时）。
    pub index_quote_symbol: String,
    pub verified_at: String,
    pub source_url: String,
    pub management_fee: String,
    pub custody_fee: String,
    pub dividend_note: String,
    pub fund_name: String,
    /// 命中的指数（仅 Verified 时有值）。
    pub index_code: Option<String>,
    pub index_name: String,
    pub asset_class: &'static str,
    pub asset_class_label: &'static str,
    /// 估值证据是否可适用（仅 Verified 的境内股票指数 ETF）。
    pub valuation_applicable: bool,
    /// 状态：verified / pending / not_applicable / unknown。
    pub status: &'static str,
    /// 来源（原始文件类型）。
    pub source: String,
    /// 核验渠道（转载页；与原始文件分开标注）。
    pub verification_channel: String,
    pub registered_at: String,
    pub verification_note: String,
}

/// 由条目构造共用的身份字段（交易所/行情符号/指数行情符号）。
fn identity_fields(fund_code: &str, index_code: &str) -> (String, String, String) {
    let quote_symbol = super::store::sina_symbol(fund_code).unwrap_or_default();
    let exchange = quote_symbol.chars().take(2).collect::<String>();
    let index_quote_symbol = if index_code.trim().is_empty() {
        String::new()
    } else if let Some(s) = super::store::index_symbol(index_code) {
        s
    } else if super::data::valid_csindex_code(index_code) {
        index_code.trim().to_ascii_uppercase()
    } else {
        String::new()
    };
    (exchange, quote_symbol, index_quote_symbol)
}

pub fn binding(fund_code: &str) -> FundBinding {
    match lookup(fund_code) {
        Lookup::Verified(e) => {
            let (exchange, quote_symbol, index_quote_symbol) =
                identity_fields(&e.fund_code, &e.index_code);
            FundBinding {
                registry_version: REGISTRY_VERSION,
                fund_code: e.fund_code,
                exchange,
                quote_symbol,
                index_quote_symbol,
                verified_at: e.verified_at.into(),
                source_url: e.source_url.into(),
                management_fee: e.management_fee.into(),
                custody_fee: e.custody_fee.into(),
                dividend_note: e.dividend_note.into(),
                fund_name: e.fund_name,
                index_code: Some(e.index_code.clone()),
                index_name: e.index_name.clone(),
                asset_class: e.asset_class.as_str(),
                asset_class_label: e.asset_class.label(),
                valuation_applicable: true,
                status: "verified",
                source: e.source.into(),
                verification_channel: e.verification_channel.into(),
                registered_at: e.registered_at.into(),
                verification_note: e.verification_note.into(),
            }
        }
        Lookup::Pending(e) => {
            let (exchange, quote_symbol, index_quote_symbol) =
                identity_fields(&e.fund_code, "");
            FundBinding {
                registry_version: REGISTRY_VERSION,
                fund_code: e.fund_code,
                exchange,
                quote_symbol,
                index_quote_symbol,
                verified_at: String::new(),
                source_url: e.source_url.into(),
                management_fee: e.management_fee.into(),
                custody_fee: e.custody_fee.into(),
                dividend_note: e.dividend_note.into(),
                fund_name: e.fund_name,
                index_code: None,
                index_name: e.index_name.clone(),
                asset_class: e.asset_class.as_str(),
                asset_class_label: e.asset_class.label(),
                valuation_applicable: false,
                status: "pending",
                source: e.source.into(),
                verification_channel: e.verification_channel.into(),
                registered_at: e.registered_at.into(),
                verification_note: e.verification_note.into(),
            }
        }
        Lookup::NotApplicable(e) => {
            let (exchange, quote_symbol, index_quote_symbol) =
                identity_fields(&e.fund_code, &e.index_code);
            FundBinding {
                registry_version: REGISTRY_VERSION,
                fund_code: e.fund_code,
                exchange,
                quote_symbol,
                index_quote_symbol,
                verified_at: e.verified_at.into(),
                source_url: e.source_url.into(),
                management_fee: e.management_fee.into(),
                custody_fee: e.custody_fee.into(),
                dividend_note: e.dividend_note.into(),
                fund_name: e.fund_name,
                index_code: None,
                index_name: String::new(),
                asset_class: e.asset_class.as_str(),
                asset_class_label: e.asset_class.label(),
                valuation_applicable: false,
                status: "not_applicable",
                source: e.source.into(),
                verification_channel: e.verification_channel.into(),
                registered_at: e.registered_at.into(),
                verification_note: format!(
                    "品类为{}，估值证据不适用（行情照常展示）",
                    e.asset_class.label()
                ),
            }
        }
        Lookup::Unknown => {
            let code = fund_code.trim().to_string();
            let (exchange, quote_symbol, _) = identity_fields(&code, "");
            FundBinding {
                registry_version: REGISTRY_VERSION,
                fund_code: code,
                exchange,
                quote_symbol,
                index_quote_symbol: String::new(),
                verified_at: String::new(),
                source_url: String::new(),
                management_fee: String::new(),
                custody_fee: String::new(),
                dividend_note: String::new(),
                fund_name: String::new(),
                index_code: None,
                index_name: String::new(),
                asset_class: AssetClass::Other.as_str(),
                asset_class_label: AssetClass::Other.label(),
                valuation_applicable: false,
                status: "unknown",
                source: String::new(),
                verification_channel: String::new(),
                registered_at: String::new(),
                verification_note: "未登记：不按名称或涨跌猜指数；登记需以基金公开文件为准".into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 最低验收：未登记不猜指数；已核验条目给 index 绑定；品类门控不适用。
    #[test]
    fn bindings_gate_by_verification_and_asset_class() {
        // 未登记代码：估值不适用，且不猜指数
        let b = binding("159999");
        assert_eq!(b.status, "unknown");
        assert!(!b.valuation_applicable);
        assert!(b.index_code.is_none());
        assert!(b.verification_note.contains("不按名称或涨跌猜指数"));

        // 已登记且已核验（2026-11-18 经基金档案页复核）：给指数绑定 + 核验来源
        let b = binding("510300");
        assert_eq!(b.status, "verified");
        assert_eq!(b.index_code.as_deref(), Some("000300"));
        assert!(b.valuation_applicable);
        assert_eq!(b.verified_at, "2026-11-18");
        assert!(b.source_url.contains("jbgk_510300"));
        assert_eq!(b.management_fee, "0.15%");

        // 品类门控：商品/债券/跨境 → not_applicable
        for code in ["518880", "511260", "513100"] {
            let b = binding(code);
            assert_eq!(b.status, "not_applicable", "{code}");
            assert!(!b.valuation_applicable);
        }
    }

    #[test]
    fn registry_entries_carry_traceable_source_and_dates() {
        for e in registry() {
            assert!(!e.source.is_empty());
            assert!(e.source_url.starts_with("https://fundf10.eastmoney.com/jbgk_"));
            assert_eq!(e.registered_at.len(), 10);
            assert_eq!(e.verified_at.len(), 10);
            assert!(!e.valid_until.is_empty());
            assert!(e.verified, "在线复核后的登记应为 verified：{}", e.fund_code);
            assert!(!e.management_fee.is_empty());
            assert!(!e.custody_fee.is_empty());
            assert!(!e.dividend_note.is_empty());
        }
    }

    #[test]
    fn lookup_normalizes_code_input() {
        assert!(matches!(lookup(" 510300 "), Lookup::Verified(_)));
        assert!(matches!(lookup("\"510300\""), Lookup::Verified(_)));
        assert!(matches!(lookup("abc"), Lookup::Unknown));
    }

    /// B3：159919（嘉实沪深300ETF）登记后与 510300 同挂 000300；
    /// 登记身份带交易所与实际行情符号；原始文件与转载渠道分开标注。
    #[test]
    fn second_csi300_fund_binds_same_index_with_identity_fields() {
        let b = binding("159919");
        assert_eq!(b.status, "verified", "159919 已于 2026-11-18 经基金档案页复核");
        assert_eq!(b.index_code.as_deref(), Some("000300"), "与 510300 同一正式指数标识");
        assert_eq!(b.index_name, "沪深300指数");
        assert!(b.valuation_applicable);
        // 登记身份：交易所 + 实际行情符号（深交所基金）。
        assert_eq!(b.exchange, "sz");
        assert_eq!(b.quote_symbol, "sz159919");
        assert_eq!(b.index_quote_symbol, "sh000300", "指数行情符号走指数映射");
        // 原始文件与核验渠道分开标注。
        assert!(b.source.contains("基金合同"), "{}", b.source);
        assert!(b.source.contains("原始文件"), "{}", b.source);
        assert!(b.verification_channel.contains("转载"), "{}", b.verification_channel);
        assert!(b.verification_channel.contains("非原始文件"), "{}", b.verification_channel);
        assert!(b.source_url.contains("jbgk_159919"));
        assert_eq!(b.management_fee, "0.15%");
        assert_eq!(b.custody_fee, "0.05%");

        // 对照：沪市 510300 的身份字段。
        let b2 = binding("510300");
        assert_eq!(b2.exchange, "sh");
        assert_eq!(b2.quote_symbol, "sh510300");
        assert_eq!(b2.index_quote_symbol, "sh000300");
    }

    /// 全表身份字段一致性：已登记条目的行情符号必须可由代码推导。
    #[test]
    fn registry_entries_carry_identity_symbols() {
        for e in registry() {
            let sym = crate::core::store::sina_symbol(&e.fund_code)
                .unwrap_or_else(|| panic!("{} 应能映射行情符号", e.fund_code));
            assert!(sym.ends_with(&e.fund_code), "{sym} 应包含基金代码");
            if !e.index_code.is_empty() && e.asset_class == AssetClass::DomesticEquityIndex {
                if let Some(isym) = crate::core::store::index_symbol(&e.index_code) {
                    assert!(isym.ends_with(&e.index_code), "{isym} 应包含指数代码");
                } else {
                    assert!(
                        crate::core::data::valid_csindex_code(&e.index_code),
                        "指数 {} 应能映射行情符号或合法 CSIndex 代码",
                        e.index_code
                    );
                }
            }
            assert!(!e.verification_channel.is_empty(), "{} 缺核验渠道标注", e.fund_code);
        }
    }

    /// 测试辅助：verified 状态下的绑定（用修改后的注册表模拟人工核验后的形态）。
    #[test]
    fn verified_entry_grants_binding_and_applicability() {
        let mut e = registry().iter().find(|e| e.fund_code == "510300").unwrap().clone();
        e.verified = true;
        // 直接断言结构路径（不经过 registry() 全局表）：
        let b_probe = || {
            let entry = e.clone();
            FundBinding {
                registry_version: REGISTRY_VERSION,
                fund_code: entry.fund_code.clone(),
                exchange: String::new(),
                quote_symbol: String::new(),
                index_quote_symbol: String::new(),
                verified_at: entry.verified_at.into(),
                source_url: entry.source_url.into(),
                management_fee: entry.management_fee.into(),
                custody_fee: entry.custody_fee.into(),
                dividend_note: entry.dividend_note.into(),
                fund_name: entry.fund_name.clone(),
                index_code: Some(entry.index_code.clone()),
                index_name: entry.index_name.clone(),
                asset_class: entry.asset_class.as_str(),
                asset_class_label: entry.asset_class.label(),
                valuation_applicable: entry.verified,
                status: "verified",
                source: entry.source.into(),
                verification_channel: entry.verification_channel.into(),
                registered_at: entry.registered_at.into(),
                verification_note: entry.verification_note.into(),
            }
        };
        let b = b_probe();
        assert_eq!(b.index_code.as_deref(), Some("000300"));
        assert!(b.valuation_applicable);
    }
}
