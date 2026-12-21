# 1.7.0 海外观察域（只读最小版）验收报告（2026-12-22）

- **版本基线**：`v1.5.4`（未改版本号、未改 `Cargo.toml` / `Cargo.lock`、未占用 `1.7.0` 正式发布号）
- **规格文档**：[overseas-domain-1.7.0.md](../../../rules/overseas-domain-1.7.0.md)
- **对应路线**：`docs/PLAN.md` §7.4（1.7.0 海外域：标普500 + 纳指100 + 美债）

---

## 1. 上游实时 Spike 与选源结论（2026-12-22 实测）

| 数据集 | 选定源 / 标识符 | 实测状态 | 关键核验点 |
| --- | --- | --- | --- |
| 美债名义收益率（10Y / 2Y / 2s10s） | U.S. Department of the Treasury `daily_treasury_yield_curve` CSV | HTTP 200 | 美国政府公开领域数据；曲线日 `2026-12-18`（`America/New_York`），10Y `4.98%`、2Y `4.81%`、2s10s `+0.17 pp` |
| 美债实际收益率（10Y TIPS） | U.S. Department of the Treasury `daily_treasury_real_yield_curve` CSV | HTTP 200 | 曲线日 `2026-12-18`，10Y TIPS `2.84%`；仅同日对齐时计算隐含盈亏平衡通胀 `2.14%`（跨日置空）；同时为 1.8.0 黄金域复用打底 |
| 美元兑人民币（USD/CNY） | CFETS 官方 `ccpr.json`（备源东财 `133.USDCNH`） | HTTP 200 | 官方中间价 `6.7083`（`2026-12-21 09:15` CST，`kind=central_parity`）；降级至离岸即期显式标 `offshore_spot_fallback`，绝不冒充中间价 |
| 标普500 指数日线 | 东财全球指数 `100.SPX` | HTTP 200 | 260 条日线；`2026-12-21` 收盘 `7339.08`、`MA200=7382.41`（`below`）；**官方估值恒标 `missing / OVERSEAS_INDEX_VALUATION_UNLICENSED`** |
| 纳斯达克100 指数日线 | 东财全球指数 `100.NDX100` | HTTP 200 | 260 条日线；`2026-12-21` 收盘 `27812.16`、`MA200=28255.72`（`below`）；关键纠偏：`100.NDX` 为纳斯达克综合指数，已严格区分并使用 `100.NDX100`；**官方估值恒标 `missing / OVERSEAS_INDEX_VALUATION_UNLICENSED`** |
| 国内可投 QDII ETF（CNY） | 现有 `etf_daily_with_amount` + `etf_nav_rows`（`513500` / `513100` / `159941`） | HTTP 200 | 严格同日同币种（`CNY`）折溢价；净值滞后于 A 股收盘日时诚实标 `stale / NAV_LAGS_CLOSE` 并输出共同日期，绝不跨日错配 |

---

## 2. 落地范围与架构边界

1. **后端（Rust）**：
   - 新增 `src-tauri/src/core/us_calendar.rs`（`nyse_rule_7_2_builtin`）：内置 NYSE Rule 7.2 年度 10 个法定休市日（含周六元旦不向 12-31 调休特例、历史全国哀悼日 `2025-01-09` / `2018-12-05`、13:00 ET 提前收盘日）及美国联邦夏令时（EST/EDT）转换，计算美东当前盘次与目标收盘交易日，并提供跳休市的交易日滞后统计（4 个单测）；
   - 新增 `src-tauri/src/core/overseas.rs`（Schema `shisui-overseas/1`）：纯解析函数（U.S. Treasury par/real CSV、CFETS JSON）、纯组装函数（美债/指数/QDII/重叠警告 + NYSE 交易日滞后守卫：指数滞后 ≥2 个交易日标 `stale / OVERSEAS_INDEX_STALE`，美债滞后 ≥3 个交易日标 `stale / US_TREASURY_STALE`）、SSRF 守卫隔离抓取（`get_overseas_research`），以及 6 个离线单测。
   - 登记数据源与 PIT：`src-tauri/src/core/source_registry.rs` 新增 `UsTreasury` / `FxUsdCny` / `OverseasIndex` 与 `us_treasury` / `cfets`（21 个数据集全覆盖）；`src-tauri/src/core/pit.rs` 逐项诚实登记 PIT 覆盖状态（`UsTreasury: Partial`、`FxUsdCny: Verified`、`OverseasIndex: Unverified`）。
   - 命令与阻塞隔离：`src-tauri/src/commands.rs` 新增 `get_overseas_research`（经 `tokio::task::spawn_blocking` 执行，遵守 `PLAN.md` §3 非阻塞约定）并注册于 `src-tauri/src/main.rs::generate_handler![]`。
2. **前端与演示适配（Web / Tauri / `--serve`）**：
   - `src/research-model.js` 新增纯展示映射 `overseasResearchView(data)`；
   - `src/web-adapter.js` 新增明确标注 `demo: true` 的 `demoOverseasResearch()` 与 `HANDLERS.get_overseas_research`；
   - `src/app.js` 在研判页新增独立只读子页签 `["overseas", "海外观察"]`，独立 `#overseas-controls`（`data-render-form`）与 `#overseas-research-readonly`（`data-render-readonly`），遵守 T3 渲染边界守卫（后台 A 股行情刷新不触碰海外只读槽位）。
3. **硬边界核验**：
   - 独立资产域：未修改 A 股罗盘或估值模块，不复用 A 股 PE / 股息 / 股债差；
   - 重叠风险显式披露：`overlap_warning` 明确提示标普500 与纳指100 头部大盘科技高度重叠、不合并评分；
   - 零交易指令/目标价/仓位比例/收益承诺（已由 Rust 与 Node 单测共同守卫）。

---

## 3. 验证记录（全量隔离门禁 + 隔离实网探针）

### 3.1 隔离门禁（`$env:APPDATA` 指向临时目录）

- `cargo clippy --offline --locked --all-targets -- -D warnings`：**0 警告通过**
- `scripts/test.ps1 -Smoke`：**`TEST_OK` / `SMOKE_OK`**
  - 版本一致性 / Cargo D8050 守卫 / 无隐藏 PowerShell 守卫 / 许可证完整性 / 安装器与发布链 8 项自检：全部通过
  - Rust 单测：`shisui` **622 passed / 0 failed / 1 ignored**（含 `core::us_calendar::tests` 4 测、`core::overseas::tests` 6 测）+ `shisui-setup-helper` **16 passed / 0 failed** = **638 passed**
  - Node 测试：11 项语法检查 + 10 个测试套件 **219 passed / 0 failed**（含 `research-model.test.js` 45/45、`render-boundary.test.js` 13/13、`contract-sync.test.js` 17/17 注册闭环）
  - 入口冒烟：`VERSION_INFO_OK 1.5.4`、serve 安全头/401/403/CAS/连接上限/超时/重启/ETL dry-run 全部通过

### 3.2 隔离 `--serve` 实网调用 `get_overseas_research`（2026-12-22）

通过独立 `--data-dir` 启动编译产物 `shisui.exe --serve`，经合法 `X-Shisui-Token` + `Origin` 调用 `/api/invoke` (`get_overseas_research`)，返回 `OVERSEAS_LIVE_OK`：

- **美东日历时钟（NYSE Rule 7.2）**：`et=2026-12-21 16:45 EST`, `is_trading_day=true`, `session_status=after_close`, `target_trade_date=2026-12-21`, `calendar_source=nyse_rule_7_2_builtin`
- **美债**：`status=available`, `as_of=2026-12-21` (`America/New_York`), `2s10s=+0.16 pp`, `breakeven10=2.15%`（此前 12-18 探针为 `10Y=4.98%` / `2Y=4.81%` / `10Y TIPS=2.84%`）
- **汇率**：`status=available`, `kind=central_parity`, `USD/CNY=6.7083`, `as_of=2026-12-21`, `pub=2026-12-21 9:15`
- **指数**：
  - `SPX`（标普500）：`date=2026-12-21`, `close=7339.08`, `ma200=7382.41` (`below`, 260 samples), `valuation=missing/OVERSEAS_INDEX_VALUATION_UNLICENSED`
  - `NDX100`（纳斯达克100）：`date=2026-12-21`, `close=27812.16`, `ma200=28255.72` (`below`, 260 samples), `valuation=missing/OVERSEAS_INDEX_VALUATION_UNLICENSED`
- **QDII ETF（CNY）**：
  - `513500` 标普500ETF博时：`close=2.553@2026-12-21`, `nav=2.3159@2026-12-18`, `premium=+8.81%` (`stale / NAV_LAGS_CLOSE`, `prem_as_of=2026-12-18`), `amt20d=2.09 亿`
  - `513100` 纳指ETF国泰：`close=2.216@2026-12-21`, `nav=1.8580@2026-12-18`, `premium=+15.45%` (`stale / NAV_LAGS_CLOSE`, `prem_as_of=2026-12-18`), `amt20d=2.85 亿`
  - `159941` 纳指ETF广发：`close=1.635@2026-12-21`, `nav=1.3884@2026-12-18`, `premium=+13.94%` (`stale / NAV_LAGS_CLOSE`, `prem_as_of=2026-12-18`), `amt20d=9.78 亿`
- **显式缺口（5 项）**：`SPX:valuation:OVERSEAS_INDEX_VALUATION_UNLICENSED`, `NDX100:valuation:OVERSEAS_INDEX_VALUATION_UNLICENSED`, `qdii_513500:NAV_LAGS_CLOSE`, `qdii_513100:NAV_LAGS_CLOSE`, `qdii_159941:NAV_LAGS_CLOSE`

---

## 4. 明确未覆盖项（NOT_RUN / 后续项）

1. **S&P 500 / Nasdaq-100 官方指数估值**：未取得官方许可前保持 `missing / OVERSEAS_INDEX_VALUATION_UNLICENSED`（不替代第三方估值）。
2. **未来突发性美股临时休市**：`us_calendar.rs` 覆盖 NYSE Rule 7.2 常规 10 个年度法定休市日及历史已知全国哀悼日（2018-12-05、2025-01-09），未来突发性临时休市无法预知。
3. **真实 Tauri/WebView2 桌面 GUI 视觉与键盘焦点复核**：本次在无头隔离 `--serve` 与单测下验证，桌面窗口实机视觉复核标记为 `NOT_RUN`。
4. **未发版**：版本保持 `1.5.4`，未生成安装包或替换本地签名更新源。
