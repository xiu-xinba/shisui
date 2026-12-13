//! P1.1 数据源注册表（静态登记，不改变现有抓取行为）。
//!
//! 每个数据集登记若干源，每条登记带该数据集内的 priority（0 最小/最高优先）。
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
    AhPremium,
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
            DatasetId::AhPremium => "AhPremium",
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
            DatasetId::AhPremium,
            DatasetId::EtfDaily,
            DatasetId::EtfNav,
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
#[allow(dead_code)] // P1.1 登记结构；抓取顺序接线前仅测试读取。
pub struct SourceSpec {
    pub id: &'static str,
    /// 同一 source 对不同 dataset 可有不同优先级（0 最高）。
    pub datasets: &'static [DatasetPriority],
    pub cadence: &'static str,
    pub license_url: Option<&'static str>,
    pub license_note: &'static str,
    pub enabled: bool,
}

#[allow(dead_code)] // P1.1 静态登记；抓取顺序接线前仅测试读取。
pub static SOURCES: &[SourceSpec] = &[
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
        id: "eastmoney",
        datasets: &[
            dp(DatasetId::Breadth, 0),
            dp(DatasetId::Bond10, 0),
            dp(DatasetId::Margin, 0),
            dp(DatasetId::AhPremium, 0),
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
        id: "eastmoney_fund",
        datasets: &[dp(DatasetId::EtfNav, 0)],
        cadence: "日频-T+1",
        license_url: None,
        license_note: "需逐源核对",
        enabled: true,
    },
];

/// 某数据集内启用的源，按 priority 升序（0 最高优先）。
#[allow(dead_code)] // 抓取顺序接线前仅测试读取。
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

/// 某源对指定数据集的优先级；未登记返回 None。
#[allow(dead_code)] // P1.4 路由/测试查询使用。
pub fn priority_for(source: &SourceSpec, dataset: DatasetId) -> Option<u8> {
    source
        .datasets
        .iter()
        .find(|d| d.dataset == dataset)
        .map(|d| d.priority)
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
                SOURCES.iter().any(|s| {
                    s.enabled && s.datasets.iter().any(|entry| entry.dataset == *d)
                }),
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
            vec!["csindex", "sina", "tencent"]
        );
        assert_eq!(
            daily.iter()
                .map(|s| priority_for(s, DatasetId::IndexDaily))
                .collect::<Vec<_>>(),
            vec![Some(0), Some(1), Some(2)]
        );

        let breadth = sources_for(DatasetId::Breadth);
        assert_eq!(breadth.iter().map(|s| s.id).collect::<Vec<_>>(), vec!["eastmoney", "legu"]);
        assert_eq!(sources_for(DatasetId::EtfDaily).iter().map(|s| s.id).collect::<Vec<_>>(), vec!["sina", "tencent"]);
        assert_eq!(sources_for(DatasetId::IndexPe).iter().map(|s| s.id).collect::<Vec<_>>(), vec!["csindex"]);
        assert_eq!(sources_for(DatasetId::EtfNav).first().map(|s| s.id), Some("eastmoney_fund"));
    }

    #[test]
    fn same_source_can_have_dataset_specific_priorities() {
        let sina = find_source("sina").expect("sina");
        assert_eq!(priority_for(sina, DatasetId::IndexDaily), Some(1));
        assert_eq!(priority_for(sina, DatasetId::EtfDaily), Some(0));
        let csindex = find_source("csindex").expect("csindex");
        assert_eq!(priority_for(csindex, DatasetId::IndexDaily), Some(0));
        assert_eq!(priority_for(csindex, DatasetId::IndexPe), Some(0));
        assert_eq!(priority_for(csindex, DatasetId::EtfDaily), None);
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
