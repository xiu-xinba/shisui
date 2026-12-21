# 1.7.0 海外域前置 Spike 与最小只读实现规格（标普500 / 纳指100 / 美债 / USD-CNY / QDII 折溢价）

> 状态：**前置 Spike 已完成（2026-12-22 实测验证）**；最小只读实现随本批次增量落地，**版本保持 `1.5.4`，不提前占用 `1.7.0` 版本号**。
> 对应路线图与闸门：`docs/PLAN.md` §7.4 / §7.7 / §7.8 / §8、`docs/rules/research-spike-2.0.md` §5。
> 核心源码：`src-tauri/src/core/overseas.rs`、`src-tauri/src/core/source_registry.rs`、`src-tauri/src/commands.rs`、`src/research-model.js`、`src/app.js`。

---

## 1. 硬边界与红线（逐条落实 `PLAN.md` §7.4 / §7.8）

1. **独立域，绝不混入 A 股罗盘**：海外域在研判页下设独立只读子页签「海外观察」（与「沪深300研究」「上证50研究」并列，不新增顶级导航，不进入 A 股六指数罗盘，不复用 A 股 PE / 股息 / 股债差）。
2. **美债必须使用 U.S. Treasury 官方 par yield**：直接读取美国财政部官方每日收益率曲线（10Y、2Y、派生 2s10s）及官方每日实际收益率曲线（10Y TIPS），**绝不用商业聚合器替代官方基准**。
3. **海外指数估值许可闸门**：S&P 500（S&P DJI）与 Nasdaq-100（Nasdaq）官方 PE / PB / 股息率受商业许可约束；**未获许可时估值字段一律 `Status::Missing`（原因码 `OVERSEAS_INDEX_VALUATION_UNLICENSED`），绝不用第三方估算值冒充**，只展示指数价格水平与 MA200 趋势背景。
4. **标普500 与纳指100 高度重叠披露**：纳指100 头部科技权重同时位于标普500 前列；页面与数据结构强制输出 `overlap_warning`，**不合并评分、不把两只 QDII 暴露相加当作分散配置**。
5. **双时区与 QDII 同日同币种折溢价**：
   - 美债与美股指数显式标注 `America/New_York`（美东交易日）；A 股 QDII ETF 与 CFETS 汇率中间价显式标注 `Asia/Shanghai`（北京时间）。
   - QDII 折溢价严格使用**同一 A 股交易日、同一币种（人民币 `CNY`）**的场内收盘价与基金正式单位净值（`DWJZ`）；因跨时区清算，QDII 净值通常 T+1/T+2 发布，滞后时显式标 `stale`（`NAV_LAGS_CLOSE`）并注明历史共同日，**严禁跨日错配或混用美元净值与人民币价格**。
6. **合规措辞**：只做事实观测、口径说明与缺口披露，严禁输出买卖指令、目标价、仓位比例或收益承诺。

---

## 2. 2026-12-22 实测公开源 Spike 证据与许可矩阵

以下端点已于 2026-12-22 经只读实测确认返回 `HTTP 200` 与字段结构：

| 数据集 (`DatasetId`) | 指标 | 官方/主源 URL | 实测结果（2026-12-22） | 频率 / 时区 | 许可状态 | 缺失/异常处理 |
| --- | --- | --- | --- | --- | --- | --- |
| `UsTreasury` | 10Y / 2Y Par Yield、2s10s、10Y TIPS | `home.treasury.gov` `daily_treasury_yield_curve` & `daily_treasury_real_yield_curve` CSV（按自然年） | `HTTP 200`，各 243 行（`01/02/2026..12/18/2026`）；`12/18/2026` 2Y=4.81%、10Y=4.98%、10Y TIPS=2.84% | 美东日频（`America/New_York`） | **美国联邦政府官方公开基准（公有领域）** | 跨年初自动回看上一年 CSV；`2s10s` 与 `10Y 盈亏平衡通胀代理` 仅在同日双值有效时派生；无商业源替代 |
| `FxUsdCny` | USD/CNY 汇率参考 | 主源：中国外汇交易中心 CFETS `chinamoney.com.cn/.../fx/ccpr.json`（中间价）；参考备源：东财 `133.USDCNH`（离岸即期，独立标注） | CFETS `HTTP 200`（`lastDate=2026-12-21 9:15`，`USD/CNY=6.7083`）；`USDCNH` `HTTP 200`（`6.7094`） | 北京时间工作日 09:15（`Asia/Shanghai`） | CFETS 官方公布页面（`license_url` 未单独签约，仅本机只读参考） | 备源降级时显式标注 `offshore_spot_fallback`（`USDCNH`），不冒充官方中间价 |
| `OverseasIndex` | `SPX` 标普500、`NDX100` 纳斯达克100 价格与 MA200 | 东财 `push2his`：`100.SPX`（标普500）、`100.NDX100`（纳斯达克100，**注意 `100.NDX` 为纳斯达克综合指数，已实测排除**） | `100.SPX` 260 日（`2026-12-21` 收 7337.78）；`100.NDX100` 260 日（`2026-12-21` 收 27826.89） | 美东日频（`America/New_York`） | 公开网页行情（`unverified`，仅本机研究，不含指数估值） | 不足 200 交易日 MA200 标 `insufficient_sample`；估值（PE/PB/股息/ERP）恒标 `missing` / `OVERSEAS_INDEX_VALUATION_UNLICENSED` |
| `EtfDaily` + `EtfNav` | 代表性 QDII ETF 折溢价（`513500` 标普500ETF博时、`513100` 纳指ETF国泰、`159941` 纳指ETF广发） | 复用现有 `etf_daily_with_amount`（东财→新浪→腾讯）与 `etf_nav_rows`（`pingzhongdata/{code}.js`→`lsjz`） | 三只日线与净值均 `HTTP 200`（均为人民币 `CNY` 口径） | A 股日频（`Asia/Shanghai`），净值通常 T+1/T+2 | `unverified`（同现有 ETF 通道） | 复用 `etf_metrics::premium_assess` 同日同币种校验；净值滞后标 `stale` (`NAV_LAGS_CLOSE`)，绝不跨日计算 |

---

## 3. 输出契约（`shisui-overseas/1`）

命令：`get_overseas_research`（只读；Tauri 与 `--serve` 共用，`demo` 返回明确标注的静态演示快照）。

- `schema`: `"shisui-overseas/1"`
- `generated_at`: 北京时间时间戳
- `us_timezone`: `"America/New_York"`，`cn_timezone`: `"Asia/Shanghai"`
- `treasury`: `{ status, as_of, timezone, source, license_note, y10_pct, y2_pct, spread_2s10s_pp, tips10_pct, tips_as_of, breakeven10_pct, reason }`
- `fx`: `{ status, pair, rate, as_of, published_at, timezone, source, kind, reason }`
- `indices`: `[{ code, name, benchmark, timezone, status, trade_date, close, change_1d_pct, return_20d_pct, ma200, ma200_position, samples, source, valuation_status: "missing", valuation_reason: "OVERSEAS_INDEX_VALUATION_UNLICENSED", reason }]`
- `qdii_etfs`: `[{ fund_code, fund_name, tracks_index, currency: "CNY", timezone: "Asia/Shanghai", close, close_date, unit_nav, nav_date, premium_pct, premium_status, premium_reason, avg_amount_20d_yi, source }]`
- `overlap_warning`: 明确说明标普500 与纳指100 成分高度重叠，不合并评分，不将两只 QDII 相加视为分散配置。
- `gaps`: 全量缺失/滞后/未核验原因聚合。
- `notes`: 时区差、未获许可估值边界、无交易指令声明。

---

## 4. 后续 1.7.0 完整化留待项（本轮诚实不做）

- 美国交易所完整年度法定休市日历 JSON（当前以 Treasury 官方收益率日期 + 美股指数交易日交叉验证美东最近交易日；后续可引入 NYSE 年度官方休市日历文件）。
- 标普500 / 纳指100 官方指数估值授权采购/许可核验（未获许可前永久维持 `OVERSEAS_INDEX_VALUATION_UNLICENSED`）。
- QDII 申购限额/外汇额度公告解析与 1.8.0 黄金配置域（将直接复用本轮落地的 `UsTreasury` 10Y TIPS 实际利率与 `FxUsdCny`）。
