//! P1.1 数据源注册表（静态登记，不改变现有抓取行为）。
//!
//! 每个数据集登记若干源，`priority` 在同一数据集内 0 最小（最高优先）。
//! 本模块只提供查询；抓取顺序仍由 data.rs 现有代码决定，尚未接线 SourceStatus。
//! 许可信息未核实的源必须 `license_url = None` + `license_note`，不得伪造链接。

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DatasetId {
    IndexDaily,
    Quotes,
    Breadth,
    IndexPe,
    IndexDividend,
    Bond10,
    Margin,
    EtfDaily,
    EtfNav,
}

impl DatasetId {
    pub fn as_str(self) -> &'static str {
        match self {
            DatasetId::IndexDaily => "IndexDaily",
            DatasetId::Quotes => "Quotes",
            DatasetId::Breadth => "Breadth",
            DatasetId::IndexPe => "IndexPe",
            DatasetId::IndexDividend => "IndexDividend",
            DatasetId::Bond10 => "Bond10",
            DatasetId::Margin => "Margin",
            DatasetId::EtfDaily => "EtfDaily",
            DatasetId::EtfNav => "EtfNav",
        }
    }

    #[allow(dead_code)] // 测试与后续接线使用。
    pub fn all() -> &'static [DatasetId] {
        &[
            DatasetId::IndexDaily,
            DatasetId::Quotes,
            DatasetId::Breadth,
            DatasetId::IndexPe,
            DatasetId::IndexDividend,
            DatasetId::Bond10,
            DatasetId::Margin,
            DatasetId::EtfDaily,
            DatasetId::EtfNav,
        ]
    }
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // P1.1 登记结构；抓取顺序接线前仅测试读取。
pub struct SourceSpec {
    pub id: &'static str,
    pub datasets: &'static [DatasetId],
    /// 同一数据集内 0 最小（最高优先）。
    pub priority: u8,
    pub cadence: &'static str,
    pub license_url: Option<&'static str>,
    pub license_note: &'static str,
    pub enabled: bool,
}

#[allow(dead_code)] // P1.1 静态登记；抓取顺序接线前仅测试读取。
pub static SOURCES: &[SourceSpec] = &[
    SourceSpec {
        id: "sina",
        datasets: &[DatasetId::IndexDaily, DatasetId::Quotes, DatasetId::EtfDaily],
        priority: 0,
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "tencent",
        datasets: &[DatasetId::IndexDaily, DatasetId::EtfDaily],
        priority: 1,
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对（仅备源）",
        enabled: true,
    },
    SourceSpec {
        id: "eastmoney",
        datasets: &[DatasetId::Breadth, DatasetId::Bond10, DatasetId::Margin],
        priority: 0,
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "legu",
        datasets: &[DatasetId::Breadth],
        priority: 1,
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对（仅备源）",
        enabled: true,
    },
    SourceSpec {
        id: "csindex",
        datasets: &[DatasetId::IndexPe, DatasetId::IndexDividend],
        priority: 0,
        cadence: "日频",
        license_url: None,
        license_note: "需逐源核对",
        enabled: true,
    },
    SourceSpec {
        id: "eastmoney_fund",
        datasets: &[DatasetId::EtfNav],
        priority: 0,
        cadence: "日频-T+1",
        license_url: None,
        license_note: "需逐源核对",
        enabled: true,
    },
];

/// 某数据集内启用的源，按 priority 升序（0 最高优先）。
#[allow(dead_code)] // 抓取顺序接线前仅测试读取。
pub fn sources_for(dataset: DatasetId) -> Vec<&'static SourceSpec> {
    let mut list: Vec<&'static SourceSpec> = SOURCES
        .iter()
        .filter(|s| s.enabled && s.datasets.contains(&dataset))
        .collect();
    list.sort_by_key(|s| s.priority);
    list
}

#[allow(dead_code)] // P1.1 静态登记，抓取顺序接线前仅测试读取。
pub fn find_source(id: &str) -> Option<&'static SourceSpec> {
    SOURCES.iter().find(|s| s.id == id)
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
                SOURCES.iter().any(|s| s.enabled && s.datasets.contains(d)),
                "{} 没有启用的源",
                d.as_str()
            );
        }
    }

    #[test]
    fn priority_unique_per_dataset_and_no_duplicate_pair() {
        for d in DatasetId::all() {
            let mut priorities = HashSet::new();
            for s in SOURCES.iter().filter(|s| s.datasets.contains(d)) {
                assert!(
                    priorities.insert(s.priority),
                    "{} 内 priority {} 重复（{}）",
                    d.as_str(),
                    s.priority,
                    s.id
                );
            }
        }
        let mut pairs = HashSet::new();
        for s in SOURCES {
            for d in s.datasets {
                assert!(pairs.insert((s.id, *d)), "重复登记 {} x {}", s.id, d.as_str());
            }
        }
    }

    #[test]
    fn sources_for_returns_priority_order() {
        let daily = sources_for(DatasetId::IndexDaily);
        assert_eq!(daily.first().map(|s| s.id), Some("sina"));
        assert_eq!(daily.get(1).map(|s| s.id), Some("tencent"));
        assert!(daily.windows(2).all(|w| w[0].priority <= w[1].priority));

        let breadth = sources_for(DatasetId::Breadth);
        assert_eq!(breadth.iter().map(|s| s.id).collect::<Vec<_>>(), vec!["eastmoney", "legu"]);
        assert_eq!(sources_for(DatasetId::EtfNav).first().map(|s| s.id), Some("eastmoney_fund"));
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
}
