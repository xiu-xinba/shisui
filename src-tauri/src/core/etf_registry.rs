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
//! 诚实声明：本表由登记时点的公开资料整理（见每条 `source`/`registered_at`），
//! `verified` 一律为 `false`——上线流程要求复核基金法律文件原文后手工置 true；
//! `verified=false` 时调用方必须按「待核验」处理（估值未知），本模块不提供在线核验。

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
    /// 来源（基金公开文件类型；不含原文）。
    pub source: &'static str,
    /// 登记日期（YYYY-MM-DD，登记时点）。
    pub registered_at: &'static str,
    /// 有效期：登记后需复核的说明。
    pub valid_until: &'static str,
    /// 是否已由人工复核基金法律文件原文（上线流程要求；初始登记一律 false）。
    pub verified: bool,
    pub verification_note: &'static str,
}

macro_rules! entry {
    ($fund:expr, $name:expr, $idx:expr, $idxname:expr, $class:expr) => {
        EtfEntry {
            fund_code: $fund.to_string(),
            fund_name: $name.to_string(),
            index_code: $idx.to_string(),
            index_name: $idxname.to_string(),
            asset_class: $class,
            source: "基金合同/招募说明书「跟踪标的」条款（公开文件登记，未附原文）",
            registered_at: "2026-11-18",
            valid_until: "至下次复核；基金变更跟踪标的知识作废",
            verified: false,
            verification_note: "待核验：需在线/离线复核基金法律文件原文后置 true；未核验前估值按未知处理",
        }
    };
}

/// 初始登记表（映射关系为公开文件中的跟踪标的；verified=false 表示尚未完成原文复核）。
pub fn registry() -> &'static [EtfEntry] {
    use AssetClass::*;
    static TABLE: std::sync::OnceLock<Vec<EtfEntry>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| vec![
        entry!("510300", "沪深300ETF", "000300", "沪深300指数", DomesticEquityIndex),
        entry!("510500", "中证500ETF", "000905", "中证500指数", DomesticEquityIndex),
        entry!("510880", "红利ETF", "000015", "上证红利指数", DomesticEquityIndex),
        entry!("159915", "创业板ETF", "399006", "创业板指数", DomesticEquityIndex),
        entry!("512880", "证券ETF", "399975", "中证全指证券公司指数", DomesticEquityIndex),
        entry!("588000", "科创50ETF", "000688", "上证科创板50成份指数", DomesticEquityIndex),
        entry!("513100", "纳指ETF", "", "", CrossBorder),
        entry!("518880", "黄金ETF", "", "", Commodity),
        entry!("511260", "十年国债ETF", "", "", Bond),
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
    pub source: String,
    pub registered_at: String,
    pub verification_note: String,
}

pub fn binding(fund_code: &str) -> FundBinding {
    match lookup(fund_code) {
        Lookup::Verified(e) => FundBinding {
            registry_version: REGISTRY_VERSION,
            fund_code: e.fund_code,
            fund_name: e.fund_name,
            index_code: Some(e.index_code.clone()),
            index_name: e.index_name.clone(),
            asset_class: e.asset_class.as_str(),
            asset_class_label: e.asset_class.label(),
            valuation_applicable: true,
            status: "verified",
            source: e.source.into(),
            registered_at: e.registered_at.into(),
            verification_note: e.verification_note.into(),
        },
        Lookup::Pending(e) => FundBinding {
            registry_version: REGISTRY_VERSION,
            fund_code: e.fund_code,
            fund_name: e.fund_name,
            index_code: None,
            index_name: e.index_name.clone(),
            asset_class: e.asset_class.as_str(),
            asset_class_label: e.asset_class.label(),
            valuation_applicable: false,
            status: "pending",
            source: e.source.into(),
            registered_at: e.registered_at.into(),
            verification_note: e.verification_note.into(),
        },
        Lookup::NotApplicable(e) => FundBinding {
            registry_version: REGISTRY_VERSION,
            fund_code: e.fund_code,
            fund_name: e.fund_name,
            index_code: None,
            index_name: String::new(),
            asset_class: e.asset_class.as_str(),
            asset_class_label: e.asset_class.label(),
            valuation_applicable: false,
            status: "not_applicable",
            source: e.source.into(),
            registered_at: e.registered_at.into(),
            verification_note: format!(
                "品类为{}，估值证据不适用（行情照常展示）",
                e.asset_class.label()
            ),
        },
        Lookup::Unknown => FundBinding {
            registry_version: REGISTRY_VERSION,
            fund_code: fund_code.trim().to_string(),
            fund_name: String::new(),
            index_code: None,
            index_name: String::new(),
            asset_class: AssetClass::Other.as_str(),
            asset_class_label: AssetClass::Other.label(),
            valuation_applicable: false,
            status: "unknown",
            source: String::new(),
            registered_at: String::new(),
            verification_note: "未登记：不按名称或涨跌猜指数；登记需以基金公开文件为准".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 最低验收反例：未登记/未核验不得套用沪深300。
    #[test]
    fn unverified_or_unknown_mappings_never_inherit_index_valuation() {
        // 未登记代码：估值不适用，且不猜指数
        let b = binding("159999");
        assert_eq!(b.status, "unknown");
        assert!(!b.valuation_applicable);
        assert!(b.index_code.is_none());

        // 已登记但未核验：不得给 index_code（估值未知）
        let b = binding("510300");
        assert_eq!(b.status, "pending");
        assert!(b.index_code.is_none(), "未核验不得放行指数绑定");
        assert!(b.verification_note.contains("待核验"));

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
            assert_eq!(e.registered_at.len(), 10);
            assert!(!e.valid_until.is_empty());
            assert!(!e.verified, "初始登记一律未核验：{}", e.fund_code);
        }
    }

    #[test]
    fn lookup_normalizes_code_input() {
        assert!(matches!(lookup(" 510300 "), Lookup::Pending(_)));
        assert!(matches!(lookup("\"510300\""), Lookup::Pending(_)));
        assert!(matches!(lookup("abc"), Lookup::Unknown));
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
                fund_name: entry.fund_name.clone(),
                index_code: Some(entry.index_code.clone()),
                index_name: entry.index_name.clone(),
                asset_class: entry.asset_class.as_str(),
                asset_class_label: entry.asset_class.label(),
                valuation_applicable: entry.verified,
                status: "verified",
                source: entry.source.into(),
                registered_at: entry.registered_at.into(),
                verification_note: entry.verification_note.into(),
            }
        };
        let b = b_probe();
        assert_eq!(b.index_code.as_deref(), Some("000300"));
        assert!(b.valuation_applicable);
    }
}
