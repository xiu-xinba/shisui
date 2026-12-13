//! 技术观察引擎（1.2.13 起）：纯函数、可单测。
//!
//! 旧版规则（MA20/60、20 日动量、RSI(14)、60 日回撤）**保留为观察事实**，
//! 但不再输出「加仓 / 减仓」结论，也不产生评分或固定百分比建议——按任务书，
//! 技术指标只归入「技术观察」，与估值/情绪证据并列展示，不能充当独立估值证据。
//! 每条观察登记来源（`exp:shisui` 实验参数）与口径，见 docs/rules/market-review-rules.md。

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TechTone {
    /// 事实偏多（如价格在 MA20 上方）；仅描述，不含指令。
    Strong,
    /// 事实偏空（如跌破 MA20、RSI 超买）。
    Weak,
    Neutral,
}

#[derive(Clone, Debug, Serialize)]
pub struct TechObs {
    /// 稳定键（测试/前端定位）。
    pub key: &'static str,
    /// 展示文案（事实 + 数值，不含指令）。
    pub label: String,
    /// 偏强 / 偏弱 / 中性。
    pub tone: TechTone,
    /// 依据说明（口径与阈值）。
    pub basis: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SignalMetrics {
    pub ma20: f64,
    pub ma60: f64,
    pub ret20: f64,
    pub rsi14: f64,
    pub dd60: f64,
    pub ann_vol: f64,
    pub last_close: f64,
}

/// 技术观察的价格口径：未复权收盘价、不含分红。
/// 与罗盘 `compass::analysis::PRICE_BASIS` 同值；除权日会在序列里留下跳空，
/// 均线/回撤可能因此失真，界面必须如实标注。
pub const PRICE_BASIS: &str = "unadjusted_price_only_no_dividends";

/// 单只标的技术观察结果。
#[derive(Clone, Debug, Serialize)]
pub struct TechView {
    pub code: String,
    pub name: String,
    /// 价格口径标识；前端据此展示「未复权、不含分红」。
    pub price_basis: &'static str,
    /// 汇总语气（顺势与逆势超买/超卖分离校正后，仅描述用，不作为交易指令）。
    pub tone: TechTone,
    /// 顺势 4 项（MA20/均线排列/20日动量/60日回撤）单独聚合语气。
    pub trend_tone: TechTone,
    /// 逆势 RSI(14) 独立状态："overbought" / "oversold" / "neutral"。
    pub overbought_oversold: &'static str,
    pub metrics: SignalMetrics,
    pub observations: Vec<TechObs>,
}

pub fn sma(close: &[f64], n: usize) -> Option<f64> {
    if close.len() < n || n == 0 {
        return None;
    }
    Some(close[close.len() - n..].iter().sum::<f64>() / n as f64)
}

/// Wilder RSI 最后值；纯上涨=100，纯下跌=0，无波动=50。
pub fn rsi_last(close: &[f64], n: usize) -> f64 {
    rsi_last_impl(close, n)
}

fn rsi_last_impl(close: &[f64], n: usize) -> f64 {
    if n == 0 || close.len() < 2 || close.iter().any(|v| !v.is_finite()) {
        return 50.0;
    }
    let count = close.len() - 1; // 变动值个数
    if count < n {
        return 50.0;
    }
    let mut avg_gain = 0.0;
    let mut avg_loss = 0.0;
    for i in 0..n {
        let delta = close[i + 1] - close[i];
        avg_gain += delta.max(0.0);
        avg_loss += (-delta).max(0.0);
    }
    avg_gain /= n as f64;
    avg_loss /= n as f64;
    for i in n..count {
        let delta = close[i + 1] - close[i];
        let gain = delta.max(0.0);
        let loss = (-delta).max(0.0);
        avg_gain = (avg_gain * (n as f64 - 1.0) + gain) / n as f64;
        avg_loss = (avg_loss * (n as f64 - 1.0) + loss) / n as f64;
    }
    if avg_gain == 0.0 && avg_loss == 0.0 {
        return 50.0;
    }
    if avg_loss == 0.0 {
        return 100.0;
    }
    if avg_gain == 0.0 {
        return 0.0;
    }
    let rs = avg_gain / avg_loss;
    100.0 - 100.0 / (1.0 + rs)
}

/// 距 60 日高点回撤深度，0=创新高，正数=回撤比例。
pub fn drawdown_depth(close: &[f64], window: usize) -> f64 {
    let tail = &close[close.len().saturating_sub(window)..];
    let Some(&last) = tail.last() else {
        return 0.0;
    };
    if !last.is_finite() || tail.iter().any(|v| !v.is_finite()) {
        return 0.0;
    }
    let hi = tail.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !hi.is_finite() || hi <= 0.0 {
        return 0.0;
    }
    (1.0 - last / hi).max(0.0)
}

pub fn annual_vol(close: &[f64], window: usize) -> f64 {
    if close.len() < 3 || window == 0 {
        return 0.0;
    }
    let start = close.len().saturating_sub(window + 1);
    let tail = &close[start..];
    if tail.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return 0.0;
    }
    let rets: Vec<f64> = tail.windows(2).map(|w| w[1] / w[0] - 1.0).collect();
    if rets.len() < 2 {
        return 0.0;
    }
    let mean = rets.iter().sum::<f64>() / rets.len() as f64;
    let var = rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (rets.len() as f64 - 1.0);
    var.sqrt() * 242.0_f64.sqrt()
}

/// 技术观察（规则 TECH-01..05，实验参数与旧版逐条对齐）：
/// 至少需要 70 个交易日数据，不足则报错（调用方显示「证据不足」而非臆测）。
pub fn technical_observations(code: &str, name: &str, close: &[f64]) -> Result<TechView, String> {
    if close.len() < 70 {
        return Err(format!("需要至少 70 个交易日数据，当前 {}", close.len()));
    }
    if close.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err("收盘序列包含非有限或非正价格".to_string());
    }
    let last = *close.last().unwrap();
    let ma20 = sma(close, 20).unwrap();
    let ma60 = sma(close, 60).unwrap();
    let rsi14 = rsi_last(close, 14);
    let ret20 = last / close[close.len() - 21] - 1.0;
    let dd60 = drawdown_depth(close, 60);
    let ann_vol = annual_vol(close, 20);

    let mut observations: Vec<TechObs> = Vec::new();
    // TECH-01：价格 vs MA20（严格相等归入中性）
    observations.push(if (last - ma20).abs() <= 1e-12 {
        TechObs {
            key: "tech:ma20",
            label: format!("收盘 {last:.3} 与 MA20({ma20:.3}) 持平"),
            tone: TechTone::Neutral,
            basis: "收盘价与 MA20 相等（实验参数）".into(),
        }
    } else if last > ma20 {
        TechObs {
            key: "tech:ma20",
            label: format!("收盘 {last:.3} 在 MA20({ma20:.3}) 上方，短线偏强"),
            tone: TechTone::Strong,
            basis: "收盘价高于 MA20（实验参数）".into(),
        }
    } else {
        TechObs {
            key: "tech:ma20",
            label: format!("收盘 {last:.3} 跌破 MA20({ma20:.3})，短线偏弱"),
            tone: TechTone::Weak,
            basis: "收盘价低于 MA20（实验参数）".into(),
        }
    });
    // TECH-02：MA20/MA60 相对位（严格相等归入中性）
    observations.push(if (ma20 - ma60).abs() <= 1e-12 {
        TechObs {
            key: "tech:ma_align",
            label: "MA20 = MA60，中期均线粘合".into(),
            tone: TechTone::Neutral,
            basis: "MA20 与 MA60 相等（实验参数）".into(),
        }
    } else if ma20 > ma60 {
        TechObs {
            key: "tech:ma_align",
            label: "MA20 > MA60，中期多头排列".into(),
            tone: TechTone::Strong,
            basis: "MA20 与 MA60 相对位（实验参数）".into(),
        }
    } else {
        TechObs {
            key: "tech:ma_align",
            label: "MA20 < MA60，中期空头排列".into(),
            tone: TechTone::Weak,
            basis: "MA20 与 MA60 相对位（实验参数）".into(),
        }
    });
    // TECH-03：20 日动量（>+5% / <-5% / ±5% 内中性，口径与阈值严格对称一致）
    observations.push(if ret20 > 0.05 {
        TechObs {
            key: "tech:ret20",
            label: format!("20 日动量 {:+.1}%", ret20 * 100.0),
            tone: TechTone::Strong,
            basis: "20 日收益差 >+5%（实验参数）".into(),
        }
    } else if ret20 < -0.05 {
        TechObs {
            key: "tech:ret20",
            label: format!("20 日动量 {:+.1}%，偏弱", ret20 * 100.0),
            tone: TechTone::Weak,
            basis: "20 日收益差 <−5%（实验参数）".into(),
        }
    } else {
        TechObs {
            key: "tech:ret20",
            label: format!("20 日动量 {:+.1}%", ret20 * 100.0),
            tone: TechTone::Neutral,
            basis: "20 日收益差在 ±5% 内视为中性（实验参数）".into(),
        }
    });
    // TECH-04：RSI(14) 超买/超卖（>70 / <30；30–35 之间不归为超卖）
    let overbought_oversold = if rsi14 > 70.0 {
        "overbought"
    } else if rsi14 < 30.0 {
        "oversold"
    } else {
        "neutral"
    };
    observations.push(if rsi14 > 70.0 {
        TechObs {
            key: "tech:rsi",
            label: format!("RSI(14)={rsi14:.0} 超买，交易偏热"),
            tone: TechTone::Weak,
            basis: "RSI(14) >70 视为超买（实验参数）".into(),
        }
    } else if rsi14 < 30.0 {
        TechObs {
            key: "tech:rsi",
            label: format!("RSI(14)={rsi14:.0} 偏超卖"),
            tone: TechTone::Strong,
            basis: "RSI(14) <30 视为偏超卖（实验参数）".into(),
        }
    } else {
        TechObs {
            key: "tech:rsi",
            label: format!("RSI(14)={rsi14:.0}"),
            tone: TechTone::Neutral,
            basis: "RSI(14) 在 30–70 之间视为中性（实验参数）".into(),
        }
    });
    // TECH-05：60 日回撤（<1% 接近新高 / >15% 回撤偏深）
    observations.push(if dd60 < 0.01 {
        TechObs {
            key: "tech:dd60",
            label: format!("距 60 日高点仅 {:.1}%，接近创新高", dd60 * 100.0),
            tone: TechTone::Strong,
            basis: "60 日回撤 <1%（实验参数）".into(),
        }
    } else if dd60 > 0.15 {
        TechObs {
            key: "tech:dd60",
            label: format!("距 60 日高点回撤 {:.1}%，趋势偏弱", dd60 * 100.0),
            tone: TechTone::Weak,
            basis: "60 日回撤 >15%（实验参数）".into(),
        }
    } else {
        TechObs {
            key: "tech:dd60",
            label: format!("距 60 日高点回撤 {:.1}%", dd60 * 100.0),
            tone: TechTone::Neutral,
            basis: "60 日回撤在 1%–15% 之间视为中性（实验参数）".into(),
        }
    });
    // TECH-06：20 日年化波动率（非方向性事实呈现，不参与顺势投票）
    let vol_tag = if ann_vol > 0.30 {
        "波动偏高"
    } else if ann_vol < 0.12 {
        "波动较低"
    } else {
        "常规波动"
    };
    observations.push(TechObs {
        key: "tech:vol20",
        label: format!("20 日年化波动率 {:.1}%（{vol_tag}）", ann_vol * 100.0),
        tone: TechTone::Neutral,
        basis: "20 日年化波动率非方向性参考，不参与偏强/偏弱计数（实验参数）".into(),
    });

    // 顺势 4 项与逆势 RSI 分开聚合，避免主升浪/急跌末期 4:1 掩盖超买/超卖极值风险。
    let trend_strong = observations
        .iter()
        .filter(|o| {
            matches!(
                o.key,
                "tech:ma20" | "tech:ma_align" | "tech:ret20" | "tech:dd60"
            ) && o.tone == TechTone::Strong
        })
        .count();
    let trend_weak = observations
        .iter()
        .filter(|o| {
            matches!(
                o.key,
                "tech:ma20" | "tech:ma_align" | "tech:ret20" | "tech:dd60"
            ) && o.tone == TechTone::Weak
        })
        .count();
    let trend_tone = if trend_strong > trend_weak {
        TechTone::Strong
    } else if trend_weak > trend_strong {
        TechTone::Weak
    } else {
        TechTone::Neutral
    };
    let tone = if (trend_tone == TechTone::Strong && overbought_oversold == "overbought")
        || (trend_tone == TechTone::Weak && overbought_oversold == "oversold")
    {
        TechTone::Neutral
    } else {
        trend_tone
    };

    Ok(TechView {
        code: code.to_string(),
        name: name.to_string(),
        price_basis: PRICE_BASIS,
        tone,
        trend_tone,
        overbought_oversold,
        metrics: SignalMetrics {
            ma20,
            ma60,
            ret20,
            rsi14,
            dd60,
            ann_vol,
            last_close: last,
        },
        observations,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tech_view_states_the_unadjusted_price_basis() {
        let view = technical_observations("510300", "沪深300ETF", &uptrend(200)).unwrap();
        assert_eq!(view.price_basis, PRICE_BASIS);
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["price_basis"], PRICE_BASIS);
    }

    fn uptrend(n: usize) -> Vec<f64> {
        (0..n).map(|i| 1.0 * 1.01_f64.powi(i as i32)).collect()
    }

    fn downtrend(n: usize) -> Vec<f64> {
        (0..n).map(|i| 2.0 * 0.99_f64.powi(i as i32)).collect()
    }

    fn sine(n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| 1.0 + 0.06 * (i as f64 * 0.25).sin())
            .collect()
    }

    /// 旧算法迁移验收：任何输出都不得出现「加仓/减仓」结论与评分字段。
    #[test]
    fn observations_never_emit_directional_verdicts() {
        for series in [uptrend(80), downtrend(80), sine(80)] {
            let v = technical_observations("510300", "测试", &series).unwrap();
            let json = serde_json::to_string(&v).unwrap();
            assert!(!json.contains("加仓"), "不得出现加仓：{json}");
            assert!(!json.contains("减仓"), "不得出现减仓：{json}");
            assert!(!json.contains("\"score\""), "不得输出评分：{json}");
            assert!(!json.contains("仓位"), "不得输出仓位建议：{json}");
        }
    }

    #[test]
    fn uptrend_reads_strong_and_downtrend_reads_weak() {
        // 温和阶梯上行/下行（含周期性回吐使 RSI 维持在 30–70 区间）：顺势净强/净弱且未触发超买/超卖
        let up_factors = [1.015_f64, 1.012, 0.982];
        let mut mild_up = vec![1.0_f64; 80];
        for i in 1..80 {
            mild_up[i] = mild_up[i - 1] * up_factors[(i - 1) % 3];
        }
        let mild_up_view = technical_observations("510300", "测试", &mild_up).unwrap();
        assert_eq!(mild_up_view.overbought_oversold, "neutral", "RSI={}", mild_up_view.metrics.rsi14);
        assert_eq!(mild_up_view.trend_tone, TechTone::Strong);
        assert_eq!(mild_up_view.tone, TechTone::Strong);
        assert!(mild_up_view.observations.len() >= 3);

        let down_factors = [0.985_f64, 0.988, 1.018];
        let mut mild_down = vec![2.0_f64; 80];
        for i in 1..80 {
            mild_down[i] = mild_down[i - 1] * down_factors[(i - 1) % 3];
        }
        let mild_down_view = technical_observations("510300", "测试", &mild_down).unwrap();
        assert_eq!(mild_down_view.overbought_oversold, "neutral", "RSI={}", mild_down_view.metrics.rsi14);
        assert_eq!(mild_down_view.trend_tone, TechTone::Weak);
        assert_eq!(mild_down_view.tone, TechTone::Weak);
        assert!(mild_down_view
            .observations
            .iter()
            .any(|o| o.key == "tech:ma20" && o.tone == TechTone::Weak));

        // 单边连涨/连跌进入 RSI 极值区：顺势与超买/超卖分离并中和顶层 tone，不以 4:1 掩盖过热/超卖风险
        let overheated = technical_observations("510300", "测试", &uptrend(80)).unwrap();
        assert_eq!(overheated.trend_tone, TechTone::Strong);
        assert_eq!(overheated.overbought_oversold, "overbought");
        assert_eq!(overheated.tone, TechTone::Neutral);

        let oversold = technical_observations("510300", "测试", &downtrend(80)).unwrap();
        assert_eq!(oversold.trend_tone, TechTone::Weak);
        assert_eq!(oversold.overbought_oversold, "oversold");
        assert_eq!(oversold.tone, TechTone::Neutral);
    }

    #[test]
    fn oscillating_is_neutral() {
        let v = technical_observations("510300", "测试", &sine(80)).unwrap();
        assert_eq!(v.tone, TechTone::Neutral);
    }

    #[test]
    fn insufficient_data_errors() {
        assert!(technical_observations("510300", "测试", &uptrend(50)).is_err());
    }

    #[test]
    fn rsi_extremes() {
        let up: Vec<f64> = (0..40).map(|i| 1.0 * 1.02_f64.powi(i)).collect();
        let down: Vec<f64> = (0..40).map(|i| 2.0 * 0.98_f64.powi(i)).collect();
        assert!(rsi_last(&up, 14) > 95.0);
        assert!(rsi_last(&down, 14) < 5.0);
        let flat = vec![1.0; 40];
        assert!((rsi_last(&flat, 14) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn rsi_between_30_and_35_is_not_oversold() {
        let close: Vec<f64> = (0..80)
            .map(|i| 1.0 + 0.03 * (i as f64 * 0.3).sin())
            .collect();
        let rsi = rsi_last(&close, 14);
        assert!(
            rsi > 30.0 && rsi < 35.0,
            "RSI 应落在 30–35 之间，实际 {rsi:.2}"
        );
        let v = technical_observations("510300", "测试", &close).unwrap();
        let rsi_obs = v.observations.iter().find(|o| o.key == "tech:rsi").unwrap();
        assert_eq!(rsi_obs.tone, TechTone::Neutral, "RSI 在 30–35 之间应为中性");
    }

    #[test]
    fn drawdown_and_vol() {
        assert!(drawdown_depth(&uptrend(80), 60).abs() < 1e-9);
        assert!(annual_vol(&uptrend(80), 20) >= 0.0);
    }

    #[test]
    fn rsi_last_and_drawdown_handle_empty_and_non_positive_inputs() {
        assert_eq!(rsi_last(&[], 14), 50.0);
        assert_eq!(rsi_last(&[1.0], 14), 50.0);
        assert_eq!(rsi_last(&[1.0, 2.0], 0), 50.0);

        assert_eq!(drawdown_depth(&[], 60), 0.0);
        assert_eq!(drawdown_depth(&[0.0, 0.0], 60), 0.0);
        assert_eq!(drawdown_depth(&[-2.0, -1.0], 60), 0.0);
        assert_eq!(drawdown_depth(&[0.0, -1.0], 60), 0.0);
        assert_eq!(drawdown_depth(&[f64::NAN, 1.0], 60), 0.0);

        let mut with_zero = uptrend(80);
        with_zero[59] = 0.0;
        assert!(technical_observations("510300", "测试", &with_zero).is_err());

        let mut with_neg = uptrend(80);
        with_neg[10] = -1.5;
        assert!(technical_observations("510300", "测试", &with_neg).is_err());

        let mut with_nan = uptrend(80);
        with_nan[40] = f64::NAN;
        assert!(technical_observations("510300", "测试", &with_nan).is_err());

        let mut with_inf = uptrend(80);
        with_inf[70] = f64::INFINITY;
        assert!(technical_observations("510300", "测试", &with_inf).is_err());
    }

    #[test]
    fn equality_boundaries_ret20_symmetry_and_vol20_observation() {
        let flat = vec![2.0; 80];
        let v_flat = technical_observations("510300", "测试", &flat).unwrap();
        assert_eq!(
            v_flat.observations.iter().find(|o| o.key == "tech:ma20").unwrap().tone,
            TechTone::Neutral,
            "last == ma20 应为中性"
        );
        assert_eq!(
            v_flat.observations.iter().find(|o| o.key == "tech:ma_align").unwrap().tone,
            TechTone::Neutral,
            "ma20 == ma60 应为中性"
        );
        assert!(
            v_flat.observations.iter().any(|o| o.key == "tech:vol20" && o.tone == TechTone::Neutral),
            "应包含非方向性年化波动率观察"
        );

        let mut s_mid = vec![1.0; 80];
        s_mid[79] = 1.02; // ret20 = +2%（在 ±5% 内）
        let v_mid = technical_observations("510300", "测试", &s_mid).unwrap();
        assert_eq!(
            v_mid.observations.iter().find(|o| o.key == "tech:ret20").unwrap().tone,
            TechTone::Neutral,
            "+2% 应在 ±5% 中性区间内"
        );

        let mut s_strong = vec![1.0; 80];
        s_strong[79] = 1.06; // ret20 = +6% (> +5%)
        let v_strong = technical_observations("510300", "测试", &s_strong).unwrap();
        assert_eq!(
            v_strong.observations.iter().find(|o| o.key == "tech:ret20").unwrap().tone,
            TechTone::Strong
        );

        let mut s_weak = vec![1.0; 80];
        s_weak[79] = 0.94; // ret20 = -6% (< -5%)
        let v_weak = technical_observations("510300", "测试", &s_weak).unwrap();
        assert_eq!(
            v_weak.observations.iter().find(|o| o.key == "tech:ret20").unwrap().tone,
            TechTone::Weak
        );
    }
}
