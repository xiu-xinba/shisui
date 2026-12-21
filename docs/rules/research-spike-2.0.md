# 拾穗 2.0 研究 Spike 规格：数据就绪矩阵、口径契约、估值状态机与样本外 Walk-Forward 方案

> 状态：**已定稿并对齐源码**（2026-12-21；基线版本 `1.5.3`，不改版本号）。
> 对应账本与路线图：`docs/PLAN.md` §7 / §8、`docs/acceptance/shisui/backlog-ledger-2026-12-16/report.md`（`A-02`）。
> 关联规则与实证报告：
> - 市场证据规则 v1（5 年窗口）：`docs/rules/market-review-rules.md`（`shisui-market-review/1`）
> - 1.4.0 真实样本外 Walk-Forward 诊断报告：`docs/acceptance/shisui/compass-walkforward-2026-12-21/report.md`（`A-03`）
> - 核心源码：`src-tauri/src/core/compass.rs`、`src-tauri/src/core/compass/analysis.rs`、`src-tauri/src/core/compass/analysis/walk_forward.rs`、`src-tauri/src/core/compass/analysis/real_data.rs`、`src-tauri/src/core/compass/etf_evidence.json`、`src-tauri/src/core/source_registry.rs`。

---

## 0. 设计原则与红线

1. **先证据与口径，后状态机与回测**：严禁先画 UI 或拍脑袋定阈值，再反推数据。矩阵中 `availability != available` 的特征即使被调用方传入数值，也会在 `CompassInput::sanitize()` 中被清空并保留原始 `missing_reason`。
2. **真零与缺失严格分离**：缺失、过期、样本不足一律输出 `null` + 稳定原因码（`Status::Missing` / `Stale` / `InsufficientSample` / `NotApplicable`），禁止填 `0`、禁止跨指数借用、禁止把旧缓存或当前快照伪装为历史每日数据。
3. **指数归因 ≠ ETF 可交易净收益**：`TradableBasis` 明确区分 `index_attribution`、`etf_price`、`etf_product`、`market_context`、`unavailable`。指数价格收益一律标为 `unadjusted_price_only_no_dividends`，不得改写为策略净收益或 ETF 可交易收益。
4. **合规与无交易指令边界**：所有状态、情景、四问、诊断报告均为客观事实与条件组合，严禁输出买卖指令、目标价、系统仓位比例或收益承诺；纪律字段（期限、风险预算、计划批次、触发条件、反事实、复盘日期）完全由用户自行填写，系统不代填。
5. **科学诚实准入门槛**：Walk-Forward 评估在未满足总收益/复权序列、ETF 费用、跟踪/折溢价、税费/滑点、分红、牛熊震荡检验及历史发布时间（PIT）核验前，`conclusion_allowed` 必须恒为 `false`、`stage_conclusion` 必须恒为 `None`，只输出客观统计与阻断项。

---

## 1. 数据就绪矩阵（1.4.0 ETF 罗盘六大核心指数）

核心覆盖 6 只指数（`REAL_INDEX_CODES`）：`000300`（沪深300）、`000016`（上证50）、`000905`（中证500）、`399006`（创业板）、`000688`（科创50）、`H30269`（中证红利低波动）。规则版本：`COMPASS_RULE_VERSION = "shisui-compass-readiness/1"`。

> **许可状态声明**：`src-tauri/src/core/source_registry.rs` 中全部 14 个公开来源的 `license_url` 当前均为 `None`，`license_status = "unverified"`。本矩阵仅用于个人本机研究与缓存，**不得视为已取得公开再分发许可**。

### 1.1 代表性 ETF 确定性选择规则（`etf_evidence.json`，schema `shisui-compass-evidence/1`）

- 仅允许 `verified = true` 的已核验候选参与（禁止按名称或涨跌猜指数）；证据核对日 `2026-12-03`，规模截至 `2026-09-30`，来源为东方财富基金档案「基本概况」页（转载基金合同/招募说明书）。
- **流动性/规模门槛**：净资产 `≥ 10 亿元`（`ADEQUATE_SCALE_YI = 10.0`）且已知 20 日成交额 `≥ 0.5 亿元`（`ADEQUATE_TURNOVER_20D_YI = 0.5`；缺净资产时以 20 日成交额 `≥ 0.5 亿元` 判定）。
- **确定性排序**：达标候选按「综合费率（管理+托管）升序 → 跟踪误差升序 → 净资产降序 → 20 日成交额降序 → 基金代码升序」；未达标候选排在达标之后按规模/成交额降序；全部缺失不得填 `0`（返回 `ETF_SCALE_AND_TURNOVER_MISSING`）。

| 指数代码 | 指数名称 | 选中代表 ETF | 综合费率 | 规模（亿元，`2026-09-30`） | 已核验备选 |
| --- | --- | --- | --- | --- | --- |
| `000300` | 沪深300 | `510300` 沪深300ETF华泰柏瑞 | 0.20%（0.15%+0.05%） | 1068.79 | `159919`（317.63 亿，0.20%） |
| `000016` | 上证50 | `510050` 上证50ETF华夏 | 0.20%（0.15%+0.05%） | 203.80 | `510100`（27.86 亿，0.20%） |
| `000905` | 中证500 | `510500` 中证500ETF南方 | 0.20%（0.15%+0.05%） | 419.08 | `159922`（84.87 亿，0.20%） |
| `399006` | 创业板 | `159915` 创业板ETF易方达 | 0.20%（0.15%+0.05%） | 650.43 | `159952`（116.03 亿，0.20%） |
| `000688` | 科创50 | `588000` 科创50ETF华夏 | 0.20%（0.15%+0.05%） | 941.29 | `588080`（425.03 亿，0.20%） |
| `H30269` | 红利低波 | `563020` 红利低波ETF易方达 | 0.20%（0.15%+0.05%） | 124.48 | `159547`（16.36 亿，0.20%）、`512890`（312.87 亿，0.60%）、`560150`（7.55 亿，0.50%） |

> 注：`H30269` 按「达标后低费率优先」规则选中 `563020`（0.20%，124.48 亿）而非 `512890`（0.60%，312.87 亿），体现费率优先于超额规模的确定性规则。

### 1.2 指标就绪矩阵（指标 → 主源/备源 → 频率 → 样本窗 → 许可 → 缺失策略）

| 指标组 | 指标 (`metric`) | 主源 → 备源 | 频率 / 窗口 | 归属 (`TradableBasis`) | 许可状态 | 缺失/异常处理策略 |
| --- | --- | --- | --- | --- | --- | --- |
| 估值 | `index_pe` / `index_pe_percentile` | `000300/000016/000905/000688/H30269`: `csindex`（日频，25s 超时；`csindex_kline_uncached` 拉取全量日线时同步经 `valid_pe_db_rows` 预热 SQLite `index_valuation`，避免紧随其后的 PE 拉取重复下载 1.8 MB）→ `danjuan` → `sqlite_local`；`399006`: `danjuan`（周频历史+日快照）→ `sqlite_local` | 近 **10 自然年**，`≥500` 有效样本；并列 0.5 计权 | `index_attribution` | `unverified` | 域外 `(0, 10000]` 判无效；同日不同值判 `PE_VALUE_CONFLICT`；最新日非评估日判 `PE_STALE`；CSIndex 主源降级至 `danjuan`/`sqlite_local` 时如实标注实际提供方并写入 `PE_SOURCE_FALLBACK:*`；`399006` 周频约 516 点满 500 门槛后窗口较短，样本不足保持 `insufficient_sample` |
| 估值 | `index_pb` / `index_pb_percentile` | `danjuan`（周频历史+日快照）+ `sqlite_local` | 近 10 自然年，`≥500` 样本；域 `(0, 200]` | `index_attribution` | `unverified` | 科创50（`000688`）因上市年限不足 10 年周频样本 <500，返回 `index_pb_percentile:SAMPLE_INSUFFICIENT`，不补填 |
| 估值 | `index_dividend_yield` / `index_dy_spread` | `csindex` `indicator.xls`（近 ~20 交易日）→ `danjuan` 日快照 → `sqlite_local`；`399006`: `danjuan`；匹配东财 `bond10` | 同日交集，滞后 `≤7` 日；域 `(0, 50]` | `index_attribution` | `unverified` | 无共同日判 `NO_COMMON_DATE`；历史回溯期无 CSIndex 历史股息文件时标 `HISTORICAL_SNAPSHOT_ONLY`；仅红利指数（`H30269`）允许低股息率差独立触发高估 |
| 估值 | `index_erp` | `100 / PE − 10Y国债`（`bond10` 为东财 `RPTA_WEB_TREASURYYIELD`） | 同日交集，滞后 `≤7` 日 | `index_attribution` | `unverified` | PE 冲突/无效/缺失或国债缺失时直接缺失；按实际 PE 提供方归属为 `csindex + 国债` / `danjuan + 国债` / `sqlite_local + 国债` |
| 价格/趋势 | `price_percentile` | `000300/000016/000905`: `csindex→sina→tencent`；`399006`: `sina→tencent→cnindex`；`000688`: `sina→tencent`；`H30269`: `csindex` 专用路径 | `PRICE_PERCENTILE_BARS = 2500` 交易日（约 10 年）；最小评估 500 | `index_attribution` | `unverified` | 科创50 仅约 1689 交易日，返回 `HISTORY_UNDER_10Y`；点位分位仅作价格背景，**不参与估值定档** |
| 趋势 | `ma200` | `IndexDaily` | 最近 `200` 交易日收盘均值；滞后 `>6` 日判 `DATA_STALE` | `index_attribution` | `unverified` | 少于 200 交易日返回 `SAMPLE_INSUFFICIENT` |
| 趋势 | `macd_weekly` / `macd_monthly` | `IndexDaily` 聚合已完成周期 | EMA(12,26,9)，至少 `MIN_MACD_BARS = 35` 根已完成 bar | `index_attribution` | `unverified` | 见 §2.2 防未来函数规则；未完成周期一律剔除，违者报 `FEATURE_BAR_INCOMPLETE` |
| 量能 | `volume_percentile` | `IndexDaily` | 最近 `250` 交易日成交量分位 | `index_attribution` | `unverified` | 窗口内任一日成交量 `≤0` 或非有限判 `VOLUME_INVALID` |
| ETF 产品 | `etf_fee` / `etf_scale` | `etf_evidence.json`（固定证据日 `2026-12-03` / `2026-09-30`） | 静态证据，仅在 `date >= verified_at` 生效 | `etf_product` | `unverified` | 历史日期标 `HISTORICAL_PRODUCT_EVIDENCE_MISSING`，防今天规模回流过去 |
| ETF 产品 | `etf_liquidity_20d` | `etf_daily_with_amount`（东财→新浪→腾讯→SQLite） | 20 日均成交额（亿元） | `etf_product` | `unverified` | 仅 `date >= verified_at` 且样本足时有效；缺失标 `ETF_LIQUIDITY_SAMPLE_INSUFFICIENT` |
| ETF 产品 | `etf_premium_discount` / `etf_tracking_error` | 净值 `eastmoney_fund` → `tiantian` `lsjz` → SQLite；收盘价 `etf_daily` | 同日折溢价；60 共同交易日窗口（≥30 日差，无断档/非相邻/分红事件） | `etf_product` | `unverified` | 净值 T+1 滞后判 `NAV_LAGS_CLOSE`（`stale`）；分红窗口停算年化误差（`TRACKING_DIVIDEND_EVENT`）；不填 0 |
| 市场背景 | `margin_market_balance` / `margin_pct_float` / `ah_premium` / `valuation_scissors` / `market_advance_decline` | 东财（两融/HSAHP/涨跌分布→乐咕）、CSIndex（300/500 剪刀差） | 当前快照，仅在 `as_of` 附近 `±7` 日进入 | `market_context` | `unverified` | 历史回放日期标 `HISTORICAL_SNAPSHOT_ONLY`，防止把当日情绪带入历史回测 |
| 质量（未接入） | `index_weighted_roe` / `index_earnings_growth` / `index_payout_ratio` | 无同口径指数加权历史财报源 | — | `unavailable` | `not_applicable` | 恒为 `Missing`（`NO_FUNDAMENTAL_WEIGHTS` / `NO_FUNDAMENTAL_SERIES` / `NO_DIVIDEND_PAYOUT_SERIES`）；`PB/PE` 仅提供 `implied_roe_proxy` 代理参考，不参与评分 |
| 总收益/复权（未接入） | `total_return_series` / `adjusted_price_series` / `etf_share_flow` / `constituent_breadth_full` | 尚未具备完整全市场同口径历史源 | — | `unavailable` | `not_applicable` | 显式保留在 `UNAVAILABLE_METRICS` 与 Walk-Forward `conclusion_blockers` 中，严禁用未复权价冒充 |

> 注：市场证据规则 v1（`valuation.rs`，`shisui-market-review/1`）面向日常总览/日报使用 **5 自然年** PE 窗口；ETF 罗盘 v2（`compass.rs`，`shisui-compass-analysis/2`）升级为 **10 自然年** PE 窗口（`PE_PERCENTILE_WINDOW_YEARS = 10`），两者均要求 `PE_MIN_SAMPLES = 500` 与并列 0.5 计权，规则版本号独立区分。

---

## 2. 复权 / 总收益边界与防未来函数月/周线构造协议

### 2.1 价格与收益口径守卫

- 常量 `PRICE_BASIS = "unadjusted_price_only_no_dividends"`：当前所有指数日线均为**价格指数未复权收盘价**，不含成分股现金分红再投资；ETF 端未复权单位净值遇分红会跳减，当前无完整分红金额/除权日/全收益指数序列，**严禁重建伪总收益或伪复权价**。
- 历史可交易收益与指数价格收益之间至少存在 6 项差异：总收益分红、ETF 管理/托管费、跟踪偏离与折溢价、交易佣金/印花税/冲击滑点、申赎/流动性约束、以及跨牛熊市制样本覆盖。

### 2.2 日历对齐的周/月已完成 K 线协议（`compass.rs::build_bars_with_calendar` / `bar_complete_from_date`）

1. **周期分组**：
   - `BarPeriod::Weekly`：按 ISO 周 `(iso_year, iso_week)` 聚合日线（取该周期内最后交易日收盘价与 `last_date`）。
   - `BarPeriod::Monthly`：按自然月 `(year, month)` 聚合日线。
2. **完成判定（零未来函数）**：
   - 依据 `TradingCalendar` 计算该 bar 所属周期的最后一个交易日 `bar_complete_from_date(date, period, cal)`：
     - 仅当 `complete_from <= eval_date` 时，该周/月 bar 才视为**已完成**并进入 EMA(12)/EMA(26)/DEA(9) 计算；
     - 即使 `date < eval_date`（例如周三数据在周四评估，或月中数据在次日评估），只要该周期在 `eval_date` 尚未结束，即拒绝进入 MACD，防止在周中/月中提前偷看周期末形态。
   - `analysis.rs::check_completed_macd` 在评估入口独立二次校验，违规直接返回 `Err(FEATURE_BAR_INCOMPLETE)`，绝不静默截断。
3. **起步样本**：至少 `MIN_MACD_BARS = 35` 根已完成周/月 bar（12/26/9 稳定起步），不足返回 `Status::InsufficientSample`（`INSUFFICIENT_COMPLETED_BARS`）。

---

## 3. 预注册阈值与无记忆估值状态机（`shisui-compass-analysis/2`）

所有阈值均为源码中预注册具名常量（`src-tauri/src/core/compass/analysis.rs`），**禁止在样本上事后调参**；每次评估完全无记忆（仅由当日 `CompassInput` 决定，历史状态仅用于展示 `TransitionView`）。

### 3.1 预注册具名常量

| 常量 | 数值 | 用途 |
| --- | --- | --- |
| `PE_DEEP_UNDERVALUED_PCT` | `0.20` (20%) | 深度低估 PE 相对分位上限 |
| `PE_UNDERVALUED_PCT` | `0.30` (30%) | 低估 PE 相对分位上限 |
| `PE_ABS_UNDERVALUED_PCT` | `0.40` (40%) | 绝对安全垫加成时的低估 PE 分位上限 |
| `PE_OVERVALUED_PCT` | `0.70` (70%) | 高估 PE 相对分位下限 |
| `ERP_UNDERVALUED_MIN` | `5.0` (5.0%) | 绝对回报安全垫充足阈值（`100/PE − 10Y国债 ≥ 5.0%`） |
| `ERP_OVERVALUED_MAX` | `1.5` (1.5%) | 绝对回报恶化高估边界（`≤ 1.5%`） |
| `DY_SPREAD_UNDERVALUED_MIN` | `1.0` (+1.0pp) | 股息率差充足阈值（`股息率 − 10Y国债 ≥ +1.0%`） |
| `DY_SPREAD_OVERVALUED_MAX` | `-1.0` (-1.0pp) | 仅红利指数（`H30269`）允许的股息率差恶化边界 |
| `VOLUME_LOW_BAND` / `VOLUME_HIGH_BAND` | `0.20` / `0.80` | 250 日量能分位低/高带 |
| `BUFFETT_WARN_1/2/3` | `120 / 130 / 150` | Tier 2 巴菲特指数预留警戒线（当前 `None`） |

### 3.2 估值状态机（彻底剥离右侧技术门控）

设 `abs_good = (erp ≥ 5.0%) || (dy_spread ≥ +1.0%)`；
设 `abs_bad = is_dividend ? (erp ≤ 1.5% || dy_spread ≤ -1.0%) : (erp ≤ 1.5%)`：

1. 若 `pe_percentile` 缺失、过期或样本 `< 500` → **`ValuationState::InsufficientData`**（证据不足；不用点位分位替代）。
2. 否则按优先级判定：
   - `pe_pct ≥ 70% || abs_bad` → **`Overvalued`（高估）**
   - `pe_pct ≤ 20% && abs_good` → **`DeepUndervalued`（深度低估）**（若 `pe_pct ≤ 20%` 但绝对锚均缺失，保守封顶为 `Undervalued`）
   - `pe_pct ≤ 30% || (pe_pct ≤ 40% && abs_good)` → **`Undervalued`（低估）**
   - 其余 → **`Fair`（合理）**
3. **趋势解耦**：MA200 与周/月已完成 MACD 仅输出独立的 `TrendState`（`uptrend` / `mixed` / `downtrend` / `insufficient_evidence`，至少需 2 项有效信号），**不参与估值状态门控**；仅在 `Overvalued` 且伴随高位放量滞涨告警时映射为 `ScenarioId::OvervaluedHighVolume`。

### 3.3 预注册六情景（`SCENARIO_RULES`）

| `ScenarioId` | 中文标签 | 进入条件 | 失效条件 |
| --- | --- | --- | --- |
| `deep_undervalued` | 深度低估 | PE 分位 ≤20% 且（ERP ≥5.0% 或股息率差 ≥1.0%） | PE 分位升破 20% 或绝对安全垫收窄 |
| `undervalued` | 低估 | PE 分位 ≤30%（且绝对锚未恶化），或 PE 分位 ≤40% 且绝对安全垫充足 | PE 分位升破区间或进入深度低估 |
| `fair` | 合理 | 满足最小样本要求，处于中间估值区间且绝对回报未恶化 | 跨入低估或高估阈值 |
| `overvalued` | 高估 | PE 分位 ≥70%，或 ERP ≤1.5%（红利指数含股息率差 ≤-1.0%） | PE 分位回落至 70% 以下且绝对回报脱离恶化区间 |
| `overvalued_high_volume` | 高估·高位放量波动 | 高估区间伴随量能分位 ≥80% 与短期动量转弱 | 估值回落或量能脱离极端高位 |
| `insufficient_data` | 证据不足 | PE 分位缺失、过期或样本 <500 | 补足同口径 PE 分位后重算 |

---

## 4. 样本外 Walk-Forward 评估协议与准入闸门

实现：`src-tauri/src/core/compass/analysis/walk_forward.rs`、`real_data.rs`、`cli.rs`（`--compass-walkforward --data-dir <隔离目录>`）。

### 4.1 协议参数

- **切分方式**：默认 `split = 3/4`（`REAL_WF_SPLIT_NUM = 3`, `REAL_WF_SPLIT_DEN = 4`），`split_index` 之前仅作为样本内记录（预注册阈值不拟合、不调参）；之后进入 **3 折扩展窗口（expanding folds, `fold_count = 3`）**。
- **采样方式与前瞻窗口**：`SamplingMode::NonOverlapping`，`horizon = 20` 交易日，`sampling_step = 20`（严格非重叠，避免滚动重叠观测虚增有效样本量与自相关偏差）；另支持 `MonthlyEnd` / `QuarterlyEnd`。
- **最小样本门槛**：
  - 总体非重叠样本外数 `WF_MIN_NON_OVERLAPPING_OOS = 12`（不足则整只指数返回 `Status::InsufficientSample` + `OOS_SAMPLE_INSUFFICIENT`）。
  - 单个估值状态最小样本 `WF_MIN_STATE_SAMPLES = 5`（少于 5 个观测只报样本计数，不报均值/中位数/胜率，并写入 `STATE_SAMPLE_INSUFFICIENT`）。
- **防未来函数硬约束**：输入 `as_of` 必须严格递增（违者报 `INPUT_NOT_SORTED`）；任一特征 `as_of > eval_date` 直接报错 `FEATURE_AS_OF_FUTURE`；周/月未完成 bar 直接报错 `FEATURE_BAR_INCOMPLETE`；末期不足 20 个交易日的前瞻窗口标 `FORWARD_WINDOW_INCOMPLETE`，不插值。

### 4.2 结论准入闸门（8 项阻断清单）

`BacktestAssumptions` 默认全 `false`，只要任一项为 `false`，或任一历史可用性未验证，`conclusion_allowed` 强制为 `false`、`stage_conclusion` 强制为 `None`：

1. `PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS`（价格未复权、不含分红）
2. `TOTAL_RETURN_SERIES_MISSING`（无全收益指数 / ETF 复权总收益序列）
3. `ETF_FEES_MISSING`（未扣除管理费/托管费）
4. `TRACKING_AND_PREMIUM_MISSING`（未建模跟踪偏离与场内折溢价）
5. `TAXES_AND_SLIPPAGE_MISSING`（未建模佣金/税费/冲击滑点）
6. `DIVIDENDS_MISSING`（未计入现金分红与分红再投资）
7. `BULL_BEAR_REGIMES_NOT_TESTED`（样本外窗口未完整覆盖多轮牛熊/震荡周期）
8. `HISTORICAL_AVAILABILITY_UNVERIFIED`（历史输入的真实发布时间 `published_at` / PIT 可得性尚未核验）

> **准入判定**：当前 1.4.0 真实 Walk-Forward 诊断允许**客观展示统计分布、跨折一致性与缺口**，但**不允许**输出「策略有效」「推荐执行」等阶段性结论；上述 8 项全部满足并经独立复核前，该闸门不得放行。

---

## 5. 与后续 2.0 资产域的契约边界

为防止不同资产域的估值框架互相污染，本 Spike 锁定后续 1.5–2.0 域的隔离边界（对应 `docs/PLAN.md` §7.2–§7.8）：

| 里程碑 / 域 | 独立数据契约 | 明确禁止事项 |
| --- | --- | --- |
| **1.5.0 上证50 研究卡**（最小版已随 `v1.5.3` 发布） | 静态官方 50 名单 + 5 类行业模板 + 手工/CSV schema v3 严格 PIT 财报 | 不评分、不买卖信号、不接未核验付费源 |
| **1.6.0 沪深300 / PIT / 自动化** | 历史 PIT 成分官方源、财报/公告发布时间 `published_at`、SZSE 份额、全市场广度、opt-in 晨间同步 | 未获历史 PIT 成分前不得宣称无幸存者偏差回测；不做通用爬虫 |
| **1.7.0 海外域（标普500 / 纳指100 / 美债）** | U.S. Treasury 官方 par yield（10Y/2Y/2s10s/TIPS）、USD/CNY、美东交易日历/时区、QDII 同日同币种折溢价；标普500/纳指100 指数估值须先做许可 Spike | 未获许可前海外估值标 `missing` 不得用第三方冒充；不复用 A 股 PE/ERP；展示标普500 与纳指100 重叠度，不相加当分散 |
| **1.8.0 黄金配置域** | 国内黄金 ETF（代表性规则）+ SGE Au99.99 + 10Y TIPS 实际利率 + 美元/人民币 + 溢价/跟踪 | 黄金无现金流，**严禁套用 PE/股息/质量/股票估值分位**，不进入股票 ETF 罗盘 |
| **2.0.0 产品完成度里程碑** | 统一按域组装报告、AI 仅解释冻结证据、年度复盘、术语表与 UX 收口 | 仅在所有域小步落地后发布，不做一次性大重构 |
