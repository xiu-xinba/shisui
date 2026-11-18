//! 每日研判报告：无界面拉取行情 + 计算持仓信号，生成 Markdown。
//! 由 `Shisui.exe --report` 调用，供 Windows 计划任务在收盘后自动运行。
use std::fmt::Write as _;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::core::data::{self, MarketSnapshot};
use crate::core::signals::{self, EtfSignal};
use crate::core::store::{self, Holding};

struct HoldingResult {
    holding: Holding,
    signal: Option<EtfSignal>,
    error: Option<String>,
}

/// 组合汇总口径：市值与成本各自覆盖“有份额且该字段有效”的持仓，
/// 浮动盈亏只累计“价格与成本同时具备”的持仓，避免缺成本被当成 0 成本。
#[derive(Debug, Default)]
struct PortfolioTotals {
    mv: f64,
    cost: f64,
    pnl_mv: f64,
    pnl_cost: f64,
    pnl_count: usize,
    missing_price: usize,
    missing_cost: usize,
    excluded: usize,
    failed: usize,
    score_sum: i32,
    score_n: usize,
}

impl PortfolioTotals {
    fn pnl(&self) -> f64 {
        self.pnl_mv - self.pnl_cost
    }

    fn pnl_pct(&self) -> Option<f64> {
        if self.pnl_cost > 0.0 {
            Some(self.pnl_mv / self.pnl_cost - 1.0)
        } else {
            None
        }
    }
}

struct Cond {
    text: &'static str,
    ok: Option<bool>,
    detail: String,
}

/// 拉取最新行情（只清当日缓存，确保收盘后拿到当日数据；历史缓存保留作回退），生成报告。
pub fn generate_daily_report() -> Result<PathBuf> {
    data::clear_today_cache();
    let snap = data::fetch_market(true).context("行情拉取失败")?;

    let mut results = Vec::new();
    for h in store::load_holdings().context("读取持仓失败")? {
        if h.code.trim().is_empty() {
            continue;
        }
        let Some(symbol) = store::sina_symbol(&h.code) else {
            results.push(HoldingResult {
                holding: h,
                signal: None,
                error: Some("代码格式无效（需 6 位数字）".into()),
            });
            continue;
        };
        let outcome = data::sina_kline(&symbol, 250)
            .map(|c| c.value)
            .map_err(|e| format!("{e:#}"))
            .and_then(|points| {
                let closes: Vec<f64> = points.iter().map(|p| p.close).collect();
                signals::etf_signal(&h.code, &h.name, &closes)
            });
        match outcome {
            Ok(sig) => results.push(HoldingResult {
                holding: h,
                signal: Some(sig),
                error: None,
            }),
            Err(e) => results.push(HoldingResult {
                holding: h,
                signal: None,
                error: Some(e),
            }),
        }
    }

    let md = render(&snap, &results);
    let dir = store::data_dir().join("reports");
    std::fs::create_dir_all(&dir).context("创建 reports 目录失败")?;
    let path = dir.join(format!("report_{}.md", snap.trade_date.replace('-', "")));
    store::write_atomic(&path, md.as_bytes())
        .with_context(|| format!("写入 {} 失败", path.display()))?;
    // latest.md 更新失败不能完全静默：失败原因落盘 latest_error.txt，
    // 状态页（AppStatus.latest_write_error）会显示；成功时清除旧记录。
    let latest_path = dir.join("latest.md");
    if let Err(e) = store::write_atomic(&latest_path, md.as_bytes()) {
        let _ = std::fs::write(dir.join("latest_error.txt"), format!("{e:#}"));
    } else {
        let _ = std::fs::remove_file(dir.join("latest_error.txt"));
    }
    Ok(path)
}

/// 读取最近一次 latest.md 写入失败的原因（无则 None）。
pub fn latest_write_error() -> Option<String> {
    let text = std::fs::read_to_string(store::data_dir().join("reports").join("latest_error.txt"))
        .ok()?;
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn portfolio_totals(results: &[HoldingResult]) -> PortfolioTotals {
    let mut t = PortfolioTotals::default();
    for r in results {
        if r.signal.is_none() {
            t.failed += 1;
        }
        if let Some(s) = &r.signal {
            t.score_sum += s.score;
            t.score_n += 1;
        }

        let shares = r.holding.shares;
        if shares <= 0.0 {
            continue;
        }
        let price = r
            .signal
            .as_ref()
            .map(|s| s.metrics.last_close)
            .filter(|p| *p > 0.0);
        let has_cost = r.holding.cost > 0.0;

        if let Some(p) = price {
            t.mv += shares * p;
            if has_cost {
                t.pnl_mv += shares * p;
                t.pnl_cost += shares * r.holding.cost;
                t.pnl_count += 1;
            }
        }
        if has_cost {
            t.cost += shares * r.holding.cost;
        } else {
            t.missing_cost += 1;
        }
        if price.is_none() {
            t.missing_price += 1;
        }
        if price.is_none() || !has_cost {
            t.excluded += 1;
        }
    }
    t
}

fn render(snap: &MarketSnapshot, results: &[HoldingResult]) -> String {
    let hs300_pe = snap.pe_rows.iter().find(|r| r.name.contains("沪深300"));
    let zz500_pe = snap.pe_rows.iter().find(|r| r.name.contains("中证500"));
    let hs300_px = snap
        .valuations
        .iter()
        .find(|v| v.name.contains("沪深300"))
        .map(|v| v.pct);
    let zz500_px = snap
        .valuations
        .iter()
        .find(|v| v.name.contains("中证500"))
        .map(|v| v.pct);
    let ret60 = if snap.idx_points.len() > 61 {
        let cs = &snap.idx_points;
        Some(cs[cs.len() - 1].close / cs[cs.len() - 61].close - 1.0)
    } else {
        None
    };

    let bottom_conds = bottom_conditions(snap, hs300_pe, hs300_px);
    let top_conds = top_conditions(snap, hs300_pe, zz500_pe, hs300_px, zz500_px, ret60);
    let b_ok = bottom_conds.iter().filter(|c| c.ok == Some(true)).count();
    let t_ok = top_conds.iter().filter(|c| c.ok == Some(true)).count();

    let temp = snap.temperature;
    let vol = snap.vol_pct;
    // 估值低位只按 PE 分位判定；PE 不可用即为未知，点位分位不冒充估值锚。
    let valuation_low = hs300_pe.map(|r| r.pct < 0.3);
    let (badge, verdict) = if t_ok >= 2 {
        (
            "过热预警",
            "顶部条件正在累积：估值偏高与情绪/量能过热若同时出现，应主动降低仓位弹性、远离高估品种。按书：顶部是“卖”的问题，不是“选”的问题。".to_string(),
        )
    } else if temp < 30.0 && vol < 0.3 {
        (
            "冷却 · 观察区",
            cooldown_verdict(temp, vol, valuation_low),
        )
    } else if snap.spread20.is_some_and(|s| s > 0.02) {
        (
            "结构市 · 核心资产占优",
            "指数分化明显：核心资产相对抗跌、高估品种继续出清。这正是书中“好股票的牛市、差股票的出清市”的现实版本——答案不在指数点位，而在持有什么。".to_string(),
        )
    } else if hs300_pe.is_none() {
        (
            "中性 · 结构市",
            "情绪与量能常态，未出现系统性机会或风险信号；但 PE 数据暂不可用，无法确认估值水平。按书：维持结构、等待信号，不追高、不豪赌。".to_string(),
        )
    } else {
        (
            "中性 · 结构市",
            "整体估值中性、情绪与量能常态，未出现系统性机会或风险信号。按书：维持结构、等待信号，不追高、不豪赌。".to_string(),
        )
    };

    let mut out = String::new();
    let _ = writeln!(out, "# 拾穗 · 每日研判 {}", snap.trade_date);
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "> 依据《李大霄投资战略（第三版）》框架量化推演。**框架推演不代表李大霄本人观点，不构成投资建议。**"
    );
    if snap.stale {
        let _ = writeln!(out, "> ⚠️ 本次部分数据为缓存回退，可能不是最新交易日。");
    }
    let _ = writeln!(out);

    // ---------- 结论 ----------
    let _ = writeln!(out, "## 一、结论");
    let _ = writeln!(out);
    let _ = writeln!(out, "**档位：{badge}**");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "底部条件 {b_ok}/{}（其余待确认） · 顶部条件 {t_ok}/{}\n",
        bottom_conds.len(),
        top_conds.len()
    );
    let _ = writeln!(out, "{verdict}\n");

    // ---------- 市场快照 ----------
    let _ = writeln!(out, "## 二、市场快照");
    let _ = writeln!(out);
    let _ = writeln!(out, "| 指标 | 数值 |");
    let _ = writeln!(out, "| --- | --- |");
    let _ = writeln!(out, "| 数据日期 | {} |", snap.trade_date);
    let _ = writeln!(out, "| 市场温度 | {:.1} / 100（{}） |", temp, snap.band);
    let _ = writeln!(
        out,
        "| 涨跌家数 | 上涨 {} / 下跌 {} / 平盘 {} |",
        snap.adv, snap.dec, snap.flat
    );
    let _ = writeln!(
        out,
        "| 两市成交额 | {}（量能 120 日分位 {:.0}%） |",
        amount(snap.amount_yi),
        vol * 100.0
    );
    let _ = writeln!(
        out,
        "| 沪深300 | {:.2}（{:+.2}%） |",
        snap.last_price,
        snap.last_pct * 100.0
    );
    if let Some(spread) = snap.spread20 {
        let _ = writeln!(
            out,
            "| 结构分化 | 上证50 − 创业板50 近 20 日收益差 {:+.1}% |",
            spread * 100.0
        );
    } else {
        let _ = writeln!(out, "| 结构分化 | —（数据不可用） |");
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "> 各分项指标的截至日期见对应章节。");
    let _ = writeln!(out);

    if !snap.indices.is_empty() {
        let _ = writeln!(out, "**当日指数**\n");
        for idx in &snap.indices {
            let _ = writeln!(
                out,
                "- {} {:.2}（{:+.2}%）",
                idx.name,
                idx.price,
                idx.pct * 100.0
            );
        }
        let _ = writeln!(out);
    }

    if !snap.risks.is_empty() {
        let _ = writeln!(out, "**风险提示**\n");
        for r in &snap.risks {
            let _ = writeln!(out, "- 【{}】{}", r.level, r.text);
        }
        let _ = writeln!(out);
    }

    // ---------- 估值 ----------
    let _ = writeln!(out, "## 三、估值与股债性价比");
    let _ = writeln!(out);
    if snap.pe_rows.is_empty() {
        let _ = writeln!(out, "PE 数据不可用。\n");
    } else {
        let _ = writeln!(out, "| 指数 | PE | 近 10 年 PE 分位 | 截至 |");
        let _ = writeln!(out, "| --- | --- | --- | --- |");
        for r in &snap.pe_rows {
            let as_of = if r.as_of.trim().is_empty() { "—" } else { r.as_of.as_str() };
            let _ = writeln!(
                out,
                "| {} | {:.1} | {:.0}% | {} |",
                r.name,
                r.pe,
                r.pct * 100.0,
                as_of
            );
        }
        let _ = writeln!(out);
    }
    if let Some(d) = &snap.dividend {
        let _ = writeln!(
            out,
            "- 沪深300 股息率：{:.2}%（较 20 个交易日前 {:+.2} 个百分点，{} 口径）",
            d.dy, d.chg20, d.date
        );
    }
    if let Some(b) = snap.bond10 {
        let as_of = snap
            .bond_as_of
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("—");
        let _ = writeln!(out, "- 10 年期国债收益率：{b:.2}%（截至 {as_of}）");
    }
    if let Some(e) = &snap.erp {
        let _ = writeln!(
            out,
            "- 股债性价比（1/PE − 10Y）：{:.2} 个百分点，近 10 年分位 {:.0}%",
            e.erp,
            e.pct * 100.0
        );
    }
    if let (Some(d), Some(b)) = (&snap.dividend, snap.bond10) {
        let diff = d.dy - b;
        let explain = if diff > 0.0 {
            "股息率高于国债，股票相对债券有配置价值"
        } else if diff < 0.0 {
            "股息率低于国债，股票相对债券的配置价值偏弱"
        } else {
            "与国债收益率基本相当"
        };
        let _ = writeln!(
            out,
            "- 股息率 − 10Y 国债：{diff:.2} 个百分点（{explain}）"
        );
    }
    let _ = writeln!(out);

    // ---------- 杠杆与资金 ----------
    let _ = writeln!(out, "## 四、杠杆与资金面");
    let _ = writeln!(out);
    match &snap.margin {
        Some(m) => {
            let as_of = if m.as_of.trim().is_empty() { "—" } else { m.as_of.as_str() };
            let _ = writeln!(
                out,
                "- 融资余额 {}，占流通市值 {:.2}%（截至 {}）",
                amount(m.rzye_yi),
                m.pct_float,
                as_of
            );
            let _ = writeln!(
                out,
                "- 融资余额 20 日变化 {:+.1}%，近 10 日融资净买入 {:+.0} 亿元",
                m.chg20 * 100.0,
                m.net_buy_10d_yi
            );
        }
        None => {
            let _ = writeln!(out, "- 两融数据不可用。");
        }
    }
    match snap.etf_vol_pct {
        Some(v) => {
            let _ = writeln!(
                out,
                "- 宽基 ETF（510300）成交活跃度 60 日分位 {:.0}%（份额级数据不可得，以成交活跃度为代理）",
                v * 100.0
            );
        }
        None => {
            let _ = writeln!(out, "- ETF 成交活跃度不可用。");
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "> 汇金 / 社保 / 外资动向无公开实时数据，需人工跟踪，本报告不臆测。\n"
    );

    // ---------- 条件核对 ----------
    let _ = writeln!(out, "## 五、底 / 顶条件核对");
    let _ = writeln!(out);
    let _ = writeln!(out, "### 底部条件（钻石底 / 婴儿底模板）{b_ok}/{}", bottom_conds.len());
    let _ = writeln!(out);
    for c in &bottom_conds {
        render_cond(&mut out, c);
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "### 顶部条件（地球顶模板）{t_ok}/{}", top_conds.len());
    let _ = writeln!(out);
    for c in &top_conds {
        render_cond(&mut out, c);
    }
    let _ = writeln!(out);

    // ---------- 持仓 ----------
    let _ = writeln!(out, "## 六、持仓信号");
    let _ = writeln!(out);
    if results.is_empty() {
        let _ = writeln!(out, "暂无持仓。可在软件「持仓」页添加，或从截图 OCR 导入。\n");
    } else {
        let _ = writeln!(
            out,
            "| 代码 | 名称 | 现价 | 成本 | 份额 | 浮动盈亏 | 信号 | 评分 | 20 日 | RSI14 | 60 日回撤 |"
        );
        let _ = writeln!(
            out,
            "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
        );
        for r in results {
            match &r.signal {
                Some(s) => {
                    let m = &s.metrics;
                    let pnl = if r.holding.cost > 0.0 {
                        format!(
                            "{:+.1}%",
                            (m.last_close / r.holding.cost - 1.0) * 100.0
                        )
                    } else {
                        "—".to_string()
                    };
                    let cost = if r.holding.cost > 0.0 {
                        format!("{:.3}", r.holding.cost)
                    } else {
                        "—".to_string()
                    };
                    let shares = shares_label(r.holding.shares);
                    let _ = writeln!(
                        out,
                        "| {} | {} | {:.3} | {} | {} | {} | {} | {:+} | {:+.1}% | {:.0} | {:.1}% |",
                        s.code,
                        s.name,
                        m.last_close,
                        cost,
                        shares,
                        pnl,
                        s.verdict,
                        s.score,
                        m.ret20 * 100.0,
                        m.rsi14,
                        m.dd60 * 100.0
                    );
                }
                None => {
                    let _ = writeln!(
                        out,
                        "| {} | {} | — | — | — | — | 数据错误 | — | — | — | — |",
                        r.holding.code,
                        if r.holding.name.trim().is_empty() {
                            "—"
                        } else {
                            &r.holding.name
                        }
                    );
                }
            }
        }
        let _ = writeln!(out);

        let _ = writeln!(out, "### 信号明细");
        let _ = writeln!(out);
        for r in results {
            match &r.signal {
                Some(s) => {
                    let _ = writeln!(
                        out,
                        "**{} {} —— {}（{:+}）**",
                        s.code, s.name, s.verdict, s.score
                    );
                    for reason in &s.reasons {
                        let _ = writeln!(out, "- {reason}");
                    }
                    let _ = writeln!(out);
                }
                None => {
                    let _ = writeln!(
                        out,
                        "**{} {} —— 未生成信号**\n\n- {}\n",
                        r.holding.code,
                        r.holding.name,
                        r.error.as_deref().unwrap_or("未知错误")
                    );
                }
            }
        }

        // 组合汇总
        let totals = portfolio_totals(results);
        let avg = if totals.score_n > 0 {
            Some((totals.score_sum as f64 / totals.score_n as f64).round() as i32)
        } else {
            None
        };
        let _ = writeln!(out, "### 组合汇总");
        let _ = writeln!(out);
        let _ = writeln!(out, "- 持仓市值：{}", money(totals.mv));
        if totals.cost > 0.0 {
            let _ = writeln!(out, "- 持仓成本：{}", money(totals.cost));
        }
        match totals.pnl_pct() {
            Some(pct) => {
                let _ = writeln!(
                    out,
                    "- 浮动盈亏：{}（{:+.1}%，{} 只可计算）",
                    money(totals.pnl()),
                    pct * 100.0,
                    totals.pnl_count
                );
            }
            None => {
                let _ = writeln!(out, "- 浮动盈亏：—（缺少成本或行情，无法计算组合浮盈）");
            }
        }
        if totals.excluded > 0 {
            let _ = writeln!(
                out,
                "- 另有 {} 只未计入浮盈（缺成本 {} 只 / 无行情 {} 只）",
                totals.excluded, totals.missing_cost, totals.missing_price
            );
        }
        match avg {
            Some(avg) => {
                let _ = writeln!(
                    out,
                    "- 信号平均分：{avg:+}（{} 只可计算）",
                    totals.score_n
                );
                let _ = writeln!(
                    out,
                    "- 仓位参考：{}",
                    signals::position_ref(avg, snap.temperature)
                );
            }
            None => {
                let _ = writeln!(out, "- 信号平均分：—（0 只可计算）");
                let _ = writeln!(out, "- 仓位参考：暂无可计算信号，维持现有仓位结构");
            }
        }
        let _ = writeln!(out);
    }

    // ---------- 行动清单 ----------
    let _ = writeln!(out, "## 七、行动清单（书中框架）");
    let _ = writeln!(out);
    let _ = writeln!(out, "1. 余钱：30–50 年不用、能承受波动，两条同时满足才算余钱。");
    let _ = writeln!(out, "2. 好股：只买最低估、最优质、最有竞争力的蓝筹龙头，远离高估五类（小、新、差、题材、伪成长）。");
    let _ = writeln!(out, "3. 分批：低位逆向、不追高；底部区域分批，不一次打光。");
    let _ = writeln!(out, "4. 不杠杆、不投机、少交易；用耐心替代交易。");
    let _ = writeln!(out, "5. 长期持有不等于永不卖出：价格远超价值时卖出。");
    let _ = writeln!(out, "6. 独立思考、独立决策、独立承担。");
    let _ = writeln!(out);

    let _ = writeln!(out, "---");
    let _ = writeln!(out, "数据来源：{}", snap.source_note);
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "*本报告由规则自动生成，框架推演不代表李大霄本人观点，不构成投资建议。*"
    );
    out
}

/// 冷却结论文案：估值低位已确认 / 估值可用但未到低位 / 估值不可用。
fn cooldown_verdict(temp: f64, vol: f64, valuation_low: Option<bool>) -> String {
    let lead = format!(
        "情绪与量能已到冰点（温度 {temp:.1}、量能分位 {:.0}%），",
        vol * 100.0
    );
    let tail = "——这是“冷却观察区”，不等于“钻石底”。按书：不恐慌割肉，也不豪赌抄底；只在最低估最优质的核心资产上分批。";
    match valuation_low {
        Some(true) => format!("{lead}估值也处于历史低位，但风向标与杠杆待确认{tail}"),
        Some(false) => format!("{lead}但估值尚未到历史低位、风向标与杠杆待确认{tail}"),
        None => format!("{lead}但估值数据暂不可用，风向标与杠杆待确认{tail}"),
    }
}

fn bottom_conditions(
    snap: &MarketSnapshot,
    hs300_pe: Option<&data::PeRow>,
    hs300_px: Option<f64>,
) -> Vec<Cond> {
    // 底部估值条件只看 PE；PE 缺失时点位分位仅作参考信息，不冒充「PE 条件通过」。
    let (ok1, detail1) = match (hs300_pe, hs300_px) {
        (Some(r), _) => (
            Some(r.pct < 0.3),
            format!("PE {:.1} · {:.0}% 分位", r.pe, r.pct * 100.0),
        ),
        (None, Some(p)) => (
            None,
            format!("PE 不可用；点位 {:.0}% 分位（仅参考，不计入）", p * 100.0),
        ),
        (None, None) => (None, "估值数据不可用".to_string()),
    };
    vec![
        Cond {
            text: "主要宽基估值处于低位区（沪深300 PE 分位<30%）",
            ok: ok1,
            detail: detail1,
        },
        Cond {
            text: "情绪到达冰点（温度<30）",
            ok: Some(snap.temperature < 30.0),
            detail: format!("当前 {:.1}", snap.temperature),
        },
        Cond {
            text: "量能地量（分位<30%）",
            ok: Some(snap.vol_pct < 0.3),
            detail: format!("当前 {:.0}%", snap.vol_pct * 100.0),
        },
        Cond {
            text: "核心资产结构性抗跌（20 日收益差>2%）",
            ok: snap.spread20.map(|s| s > 0.02),
            detail: snap
                .spread20
                .map(|s| format!("当前 {:+.1}%", s * 100.0))
                .unwrap_or_else(|| "数据不可用".to_string()),
        },
        Cond {
            text: "政策友好",
            ok: None,
            detail: "需人工跟踪".to_string(),
        },
        Cond {
            text: "风向标出手（汇金/社保/ETF/外资）",
            ok: None,
            detail: "需人工跟踪".to_string(),
        },
        Cond {
            text: "杠杆出清",
            ok: None,
            detail: "需人工跟踪".to_string(),
        },
    ]
}

fn top_conditions(
    snap: &MarketSnapshot,
    hs300_pe: Option<&data::PeRow>,
    zz500_pe: Option<&data::PeRow>,
    hs300_px: Option<f64>,
    zz500_px: Option<f64>,
    ret60: Option<f64>,
) -> Vec<Cond> {
    // 顶部估值条件同样只看 PE；两者都缺时点位分位只作参考，不计入判定。
    let ok1 = match (hs300_pe, zz500_pe) {
        (Some(a), Some(b)) => Some(a.pct > 0.7 || b.pct > 0.7),
        (Some(a), None) => Some(a.pct > 0.7),
        (None, Some(b)) => Some(b.pct > 0.7),
        (None, None) => None,
    };
    let detail1 = if hs300_pe.is_some() || zz500_pe.is_some() {
        format!(
            "沪深300 {} · 中证500 {}",
            hs300_pe
                .map(|r| format!("{:.0}%", r.pct * 100.0))
                .unwrap_or_else(|| "—".into()),
            zz500_pe
                .map(|r| format!("{:.0}%", r.pct * 100.0))
                .unwrap_or_else(|| "—".into())
        )
    } else if hs300_px.is_some() || zz500_px.is_some() {
        format!(
            "PE 不可用；点位 {} / {}（仅参考，不计入）",
            hs300_px
                .map(|p| format!("{:.0}%", p * 100.0))
                .unwrap_or_else(|| "—".into()),
            zz500_px
                .map(|p| format!("{:.0}%", p * 100.0))
                .unwrap_or_else(|| "—".into())
        )
    } else {
        "估值数据不可用".to_string()
    };
    vec![
        Cond {
            text: "估值整体高位（沪深300或中证500 PE 分位>70%）",
            ok: ok1,
            detail: detail1,
        },
        Cond {
            text: "情绪过热（温度>70）",
            ok: Some(snap.temperature > 70.0),
            detail: format!("当前 {:.1}", snap.temperature),
        },
        Cond {
            text: "放量滞涨（量能>70% 且指数下跌）",
            ok: Some(snap.vol_pct > 0.7 && snap.last_pct < 0.0),
            detail: format!(
                "量能 {:.0}% · 沪深300 {:+.2}%",
                snap.vol_pct * 100.0,
                snap.last_pct * 100.0
            ),
        },
        Cond {
            text: "亢奋段（近 60 日涨幅>15%）",
            ok: ret60.map(|r| r > 0.15),
            detail: ret60
                .map(|r| format!("当前 {:+.1}%", r * 100.0))
                .unwrap_or_else(|| "需 60 日数据".into()),
        },
        Cond {
            text: "产业资本减持 / 政策收紧 / 加杠杆",
            ok: None,
            detail: "需人工跟踪".to_string(),
        },
        Cond {
            text: "供给放量（IPO/解禁加速）",
            ok: None,
            detail: "需人工跟踪".to_string(),
        },
    ]
}

fn render_cond(out: &mut String, c: &Cond) {
    let mark = match c.ok {
        Some(true) => "[x]",
        Some(false) => "[ ]",
        None => "[?]",
    };
    let _ = writeln!(out, "- {mark} {}（{}）", c.text, c.detail);
}

fn amount(yi: f64) -> String {
    if yi >= 10000.0 {
        format!("{:.2} 万亿元", yi / 10000.0)
    } else {
        format!("{:.0} 亿元", yi)
    }
}

fn shares_label(shares: f64) -> String {
    if shares <= 0.0 {
        "—".to_string()
    } else if (shares.fract()).abs() < 1e-9 {
        format!("{shares:.0}")
    } else {
        format!("{shares:.2}")
    }
}

fn money(v: f64) -> String {
    let s = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0.0 {
        format!("-{out} 元")
    } else {
        format!("{out} 元")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holding(code: &str, cost: f64, shares: f64) -> Holding {
        Holding {
            code: code.to_string(),
            name: code.to_string(),
            cost,
            shares,
            ..Default::default()
        }
    }

    fn signal(price: f64, score: i32) -> EtfSignal {
        EtfSignal {
            code: "510300".to_string(),
            name: "沪深300ETF".to_string(),
            verdict: "持有",
            score,
            reasons: Vec::new(),
            metrics: signals::SignalMetrics {
                last_close: price,
                ..Default::default()
            },
        }
    }

    fn ok_row(code: &str, cost: f64, shares: f64, price: f64, score: i32) -> HoldingResult {
        HoldingResult {
            holding: holding(code, cost, shares),
            signal: Some(signal(price, score)),
            error: None,
        }
    }

    fn failed_row(code: &str, cost: f64, shares: f64) -> HoldingResult {
        HoldingResult {
            holding: holding(code, cost, shares),
            signal: None,
            error: Some("行情拉取失败".to_string()),
        }
    }

    #[test]
    fn pnl_only_counts_holdings_with_both_price_and_cost() {
        let results = vec![
            ok_row("A", 0.0, 1000.0, 4.0, 10),
            ok_row("B", 4.0, 1000.0, 4.0, 20),
        ];
        let t = portfolio_totals(&results);

        assert_eq!(t.mv, 8000.0);
        assert_eq!(t.cost, 4000.0);
        assert_eq!(t.pnl_count, 1);
        assert_eq!(t.missing_cost, 1);
        assert_eq!(t.missing_price, 0);
        assert_eq!(t.excluded, 1);
        assert_eq!(t.pnl(), 0.0);
        assert_eq!(t.pnl_pct(), Some(0.0));
        assert_eq!(t.score_n, 2);
        assert_eq!(t.score_sum, 30);
    }

    #[test]
    fn pnl_is_unavailable_when_no_holding_has_both_sides() {
        let results = vec![
            ok_row("A", 0.0, 1000.0, 4.0, 5),
            failed_row("B", 5.0, 1000.0),
        ];
        let t = portfolio_totals(&results);

        assert_eq!(t.mv, 4000.0);
        assert_eq!(t.cost, 5000.0);
        assert_eq!(t.pnl_count, 0);
        assert_eq!(t.pnl(), 0.0);
        assert_eq!(t.pnl_pct(), None);
        assert_eq!(t.missing_cost, 1);
        assert_eq!(t.missing_price, 1);
        assert_eq!(t.excluded, 2);
        assert_eq!(t.failed, 1);
    }

    #[test]
    fn pnl_matches_full_book() {
        let results = vec![
            ok_row("A", 2.5, 1000.0, 3.0, 10),
            ok_row("B", 4.5, 500.0, 4.0, -10),
        ];
        let t = portfolio_totals(&results);

        assert_eq!(t.mv, 5000.0);
        assert_eq!(t.cost, 4750.0);
        assert_eq!(t.pnl_count, 2);
        assert_eq!(t.pnl(), 250.0);
        let pct = t.pnl_pct().expect("两只有成本有行情，应可计算");
        assert!((pct - 250.0 / 4750.0).abs() < 1e-12);
        assert_eq!(t.excluded, 0);
        assert_eq!(t.failed, 0);
        assert_eq!(t.score_sum, 0);
        assert_eq!(t.score_n, 2);
    }

    #[test]
    fn cooldown_verdict_reflects_valuation_state() {
        let low = cooldown_verdict(22.3, 0.21, Some(true));
        assert!(low.contains("温度 22.3"));
        assert!(low.contains("量能分位 21%"));
        assert!(low.contains("估值也处于历史低位"));
        assert!(!low.contains("估值尚未"));
        assert!(!low.contains("估值数据暂不可用"));

        let not_low = cooldown_verdict(22.3, 0.21, Some(false));
        assert!(not_low.contains("估值尚未到历史低位"));
        assert!(!not_low.contains("估值也处于历史低位"));

        let unknown = cooldown_verdict(22.3, 0.21, None);
        assert!(unknown.contains("估值数据暂不可用"));
        assert!(!unknown.contains("估值尚未"));
    }

    #[test]
    fn shares_label_handles_zero_integer_and_fraction() {
        assert_eq!(shares_label(1000.0), "1000");
        assert_eq!(shares_label(1000.5), "1000.50");
        assert_eq!(shares_label(0.0), "—");
        assert_eq!(shares_label(-1.0), "—");
    }

    #[test]
    fn holding_table_has_aligned_shares_column() {
        let results = vec![
            ok_row("510300", 4.0, 1000.0, 4.083, 2),
            failed_row("510500", 6.0, 500.0),
        ];
        let md = render(&MarketSnapshot::default(), &results);
        let header = md
            .lines()
            .find(|l| l.starts_with("| 代码 |"))
            .expect("持仓表应有表头");
        let header_cells: Vec<&str> = header
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        assert_eq!(header_cells.len(), 11);
        assert_eq!(header_cells[4], "份额");

        let ok = md
            .lines()
            .find(|l| l.starts_with("| 510300 |"))
            .expect("应输出正常持仓行");
        let ok_cells: Vec<&str> = ok
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        assert_eq!(ok_cells.len(), 11);
        assert_eq!(ok_cells[4], "1000");

        let failed = md
            .lines()
            .find(|l| l.contains("数据错误"))
            .expect("应输出错误持仓行");
        let failed_cells: Vec<&str> = failed
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        assert_eq!(failed_cells.len(), 11);
        assert_eq!(failed_cells[4], "—");
        assert_eq!(failed_cells[6], "数据错误");
    }

    #[test]
    fn spread_unavailable_keeps_condition_unknown() {
        let snap = MarketSnapshot {
            spread20: None,
            ..MarketSnapshot::default()
        };
        let conds = bottom_conditions(&snap, None, None);
        let cond = conds
            .iter()
            .find(|c| c.text.contains("结构性抗跌"))
            .expect("应存在结构分化条件");
        assert_eq!(cond.ok, None);
        assert_eq!(cond.detail, "数据不可用");

        let snap = MarketSnapshot {
            spread20: Some(0.03),
            ..MarketSnapshot::default()
        };
        let conds = bottom_conditions(&snap, None, None);
        let cond = conds
            .iter()
            .find(|c| c.text.contains("结构性抗跌"))
            .expect("应存在结构分化条件");
        assert_eq!(cond.ok, Some(true));
        assert_eq!(cond.detail, "当前 +3.0%");
    }

    /// A8 反例：无 PE 但点位分位 10%，底部估值条件必须是「未知」，
    /// 详情只能把点位列为参考，不能标成「PE 条件通过」。
    #[test]
    fn bottom_valuation_condition_is_unknown_without_pe_even_if_point_is_low() {
        let snap = MarketSnapshot::default();
        let conds = bottom_conditions(&snap, None, Some(0.10));
        let cond = conds
            .iter()
            .find(|c| c.text.contains("低位区"))
            .expect("应存在估值条件");
        assert_eq!(cond.ok, None);
        assert!(cond.detail.contains("仅参考"), "详情应注明仅参考：{:?}", cond.detail);
        assert!(!cond.detail.contains("无 PE"));
    }

    /// A8 反例：PE 与点位均缺失 → 顶部估值条件未知。
    #[test]
    fn top_valuation_condition_is_unknown_without_pe() {
        let snap = MarketSnapshot::default();
        let conds = top_conditions(&snap, None, None, Some(0.9), Some(0.8), None);
        let cond = conds
            .iter()
            .find(|c| c.text.contains("估值整体高位"))
            .expect("应存在顶部估值条件");
        assert_eq!(cond.ok, None);
        assert!(cond.detail.contains("仅参考"), "详情应注明仅参考：{:?}", cond.detail);

        let conds = top_conditions(&snap, None, None, None, None, None);
        let cond = conds
            .iter()
            .find(|c| c.text.contains("估值整体高位"))
            .expect("应存在顶部估值条件");
        assert_eq!(cond.ok, None);
        assert_eq!(cond.detail, "估值数据不可用");
    }

    /// A8：估值未知时，中性结论不得断言「整体估值中性」。
    #[test]
    fn neutral_verdict_does_not_claim_valuation_neutral_without_pe() {
        let snap = MarketSnapshot {
            temperature: 50.0,
            vol_pct: 0.5,
            ..MarketSnapshot::default()
        };
        let md = render(&snap, &[]);
        assert!(
            md.contains("无法确认估值水平"),
            "PE 缺失时结论应说明估值未知：{md}"
        );
        assert!(!md.contains("整体估值中性"));

        // PE 可用且中性 → 才能说「整体估值中性」。
        let snap = MarketSnapshot {
            temperature: 50.0,
            vol_pct: 0.5,
            pe_rows: vec![data::PeRow {
                name: "沪深300".into(),
                pe: 12.5,
                pct: 0.4,
                as_of: "2026-11-17".into(),
            }],
            ..MarketSnapshot::default()
        };
        let md = render(&snap, &[]);
        assert!(md.contains("整体估值中性"), "PE 可用时应保留原结论：{md}");
    }

    /// A8：股息率−国债为负时不得输出「股息率高于国债」。
    #[test]
    fn dividend_minus_bond_wording_matches_sign() {
        let negative = MarketSnapshot {
            dividend: Some(data::DividendInfo {
                dy: 2.0,
                chg20: 0.0,
                date: "2026-11-18".into(),
            }),
            bond10: Some(3.0),
            ..MarketSnapshot::default()
        };
        let md = render(&negative, &[]);
        assert!(md.contains("股息率低于国债"), "负差值应说明低于国债：{md}");
        assert!(!md.contains("股息率高于国债"));

        let positive = MarketSnapshot {
            dividend: Some(data::DividendInfo {
                dy: 4.0,
                chg20: 0.0,
                date: "2026-11-18".into(),
            }),
            bond10: Some(3.0),
            ..MarketSnapshot::default()
        };
        let md = render(&positive, &[]);
        assert!(md.contains("股息率高于国债"));

        let zero = MarketSnapshot {
            dividend: Some(data::DividendInfo {
                dy: 3.0,
                chg20: 0.0,
                date: "2026-11-18".into(),
            }),
            bond10: Some(3.0),
            ..MarketSnapshot::default()
        };
        let md = render(&zero, &[]);
        assert!(md.contains("基本相当"));
    }

    #[test]
    fn failed_signal_cannot_contribute_market_value() {
        let results = vec![
            ok_row("A", 3.0, 1000.0, 4.0, 10),
            failed_row("B", 2.0, 1000.0),
        ];
        let t = portfolio_totals(&results);

        assert_eq!(t.mv, 4000.0);
        assert_eq!(t.cost, 5000.0);
        assert_eq!(t.pnl_count, 1);
        assert_eq!(t.pnl(), 1000.0);
        assert_eq!(t.missing_price, 1);
        assert_eq!(t.excluded, 1);
        assert_eq!(t.failed, 1);
        assert_eq!(t.score_n, 1);
    }
}
