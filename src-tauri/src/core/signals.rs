//! 规则信号引擎：纯函数、可单测（与 Python 版逐条对齐）。
//! 波段/中线口径：MA20/60 趋势 + 20 日动量 + RSI(14) + 60 日回撤。
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct EtfSignal {
    pub code: String,
    pub name: String,
    pub verdict: &'static str, // 加仓 / 持有 / 减仓
    pub score: i32,
    pub reasons: Vec<String>,
    pub metrics: SignalMetrics,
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
    if tail.is_empty() {
        return 0.0;
    }
    let hi = tail.iter().cloned().fold(f64::MIN, f64::max);
    (1.0 - close[close.len() - 1] / hi).max(0.0)
}

pub fn annual_vol(close: &[f64], window: usize) -> f64 {
    if close.len() < 3 {
        return 0.0;
    }
    let start = close.len().saturating_sub(window + 1);
    let tail = &close[start..];
    let rets: Vec<f64> = tail.windows(2).map(|w| w[1] / w[0] - 1.0).collect();
    if rets.len() < 2 {
        return 0.0;
    }
    let mean = rets.iter().sum::<f64>() / rets.len() as f64;
    let var = rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (rets.len() as f64 - 1.0);
    var.sqrt() * 242.0_f64.sqrt()
}

pub fn etf_signal(code: &str, name: &str, close: &[f64]) -> Result<EtfSignal, String> {
    if close.len() < 70 {
        return Err(format!("需要至少 70 个交易日数据，当前 {}", close.len()));
    }
    let last = *close.last().unwrap();
    let ma20 = sma(close, 20).unwrap();
    let ma60 = sma(close, 60).unwrap();
    let rsi14 = rsi_last(close, 14);
    let ret20 = last / close[close.len() - 21] - 1.0;
    let dd60 = drawdown_depth(close, 60);
    let ann_vol = annual_vol(close, 20);

    let mut score: i32 = 0;
    let mut reasons: Vec<String> = Vec::new();
    if last > ma20 {
        score += 1;
        reasons.push(format!(
            "收盘 {last:.3} 在 MA20({ma20:.3}) 上方，短线趋势向上"
        ));
    } else {
        score -= 1;
        reasons.push(format!("收盘 {last:.3} 跌破 MA20({ma20:.3})，短线趋势转弱"));
    }
    if ma20 > ma60 {
        score += 1;
        reasons.push("MA20 > MA60，中期多头排列".into());
    } else {
        score -= 1;
        reasons.push("MA20 < MA60，中期空头排列".into());
    }
    if ret20 > 0.0 {
        score += 1;
        reasons.push(format!("20 日涨幅 {:+.1}%，动量为正", ret20 * 100.0));
    } else if ret20 < -0.05 {
        score -= 1;
        reasons.push(format!("20 日跌幅 {:+.1}%，动量偏弱", ret20 * 100.0));
    }
    if rsi14 > 70.0 {
        score -= 1;
        reasons.push(format!("RSI(14)={rsi14:.0} 超买，追高需谨慎"));
    } else if rsi14 < 30.0 {
        score += 1;
        reasons.push(format!("RSI(14)={rsi14:.0} 偏超卖，关注反弹"));
    }
    if dd60 < 0.01 {
        score += 1;
        reasons.push(format!(
            "距 60 日高点仅 {:.1}%，接近创新高，走势强势",
            dd60 * 100.0
        ));
    } else if dd60 > 0.15 {
        score -= 1;
        reasons.push(format!(
            "距 60 日高点回撤 {:.1}%，趋势偏弱",
            dd60 * 100.0
        ));
    }

    let verdict = if score >= 2 {
        "加仓"
    } else if score <= -2 {
        "减仓"
    } else {
        "持有"
    };

    Ok(EtfSignal {
        code: code.to_string(),
        name: name.to_string(),
        verdict,
        score,
        reasons,
        metrics: SignalMetrics {
            ma20,
            ma60,
            ret20,
            rsi14,
            dd60,
            ann_vol,
            last_close: last,
        },
    })
}

/// 仓位参考文案（与 Python 版一致）。
pub fn position_ref(avg_score: i32, temperature: f64) -> String {
    let base = if avg_score >= 2 {
        "信号整体偏多，可考虑小幅上调风险仓位（如 +5%~15%）"
    } else if avg_score <= -2 {
        "信号整体偏空，可考虑小幅下调风险仓位（如 -5%~15%）"
    } else {
        "信号整体中性，建议维持现有仓位结构"
    };
    if temperature > 70.0 {
        format!("{base}；当前市场偏过热，避免追高，分批操作")
    } else if temperature < 30.0 {
        format!("{base}；当前市场偏冷却，分批布局、留足现金")
    } else {
        base.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn uptrend_scores_bullish() {
        let s = etf_signal("510300", "测试", &uptrend(80)).unwrap();
        assert_eq!(s.verdict, "加仓");
        assert!(s.score >= 2);
        assert!(s.reasons.len() >= 3);
    }

    #[test]
    fn downtrend_scores_bearish() {
        let s = etf_signal("510300", "测试", &downtrend(80)).unwrap();
        assert_eq!(s.verdict, "减仓");
        assert!(s.score <= -2);
    }

    #[test]
    fn oscillating_holds() {
        let s = etf_signal("510300", "测试", &sine(80)).unwrap();
        assert_eq!(s.verdict, "持有");
        assert!(s.score > -2 && s.score < 2);
    }

    #[test]
    fn insufficient_data_errors() {
        assert!(etf_signal("510300", "测试", &uptrend(50)).is_err());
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
        let s = etf_signal("510300", "测试", &close).unwrap();
        assert!(
            !s.reasons.iter().any(|r| r.contains("偏超卖")),
            "RSI 在 30–35 之间不应再加偏超卖分：{:?}"
        , s.reasons);
    }

    #[test]
    fn drawdown_and_vol() {
        assert!(drawdown_depth(&uptrend(80), 60).abs() < 1e-9);
        assert!(annual_vol(&uptrend(80), 20) >= 0.0);
    }

    #[test]
    fn position_ref_words() {
        assert!(position_ref(3, 50.0).contains("上调"));
        assert!(position_ref(-3, 50.0).contains("下调"));
        assert!(position_ref(0, 50.0).contains("维持"));
        assert!(position_ref(3, 80.0).contains("过热"));
        assert!(position_ref(-1, 20.0).contains("冷却"));
    }
}
