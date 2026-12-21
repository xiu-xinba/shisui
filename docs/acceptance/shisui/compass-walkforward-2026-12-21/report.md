# 1.4.0 ETF 罗盘真实样本外 Walk-Forward 诊断报告与收口验收（2026-12-21）

- 验收日期：2026-12-21（Asia/Shanghai）
- 基线版本：`1.5.3`（`installer/version.4th = 0`，未改版本、未触碰 `Cargo.toml`/`Cargo.lock`、未触碰真实 `%APPDATA%\ashare-quant`）
- 对应账本与路线图：`docs/acceptance/shisui/backlog-ledger-2026-12-16/report.md`（`A-03`）、`docs/PLAN.md` §7.1 / §8
- 配套方法论规格：[`docs/rules/research-spike-2.0.md`](../../../rules/research-spike-2.0.md)（`A-02`）

---

## 1. 结论摘要

1. **真实 6 指数隔离样本外诊断已跑通并冻结证据**：在完全隔离的 `$env:APPDATA` 与 `--data-dir` 目录下运行真实生产诊断入口 `shisui.exe --compass-walkforward`，返回 `COMPASS_WALKFORWARD_OK`（`exit 0`，全局缺口 `global_gaps = 0`）。
2. **实测暴露并修复了 3 处生产数据装配缺陷**：
   - **缺陷 1（`000016` 回退周频根因）**：`csindex_kline_uncached` 拉取 1.75 MB 的 `index-perf` JSON（已含完整日频 `peg`/PE 列）后丢弃 PE，紧接着 `index_pe_series_for("000016")` 0ms 内对同一 1.75 MB URL 二次发起全量请求触发上游限流超时，被迫降级至 `danjuan` 周频（516 点），导致 `000016` 仅有 17 条输入、1 笔样本外。修复后（`kline.rs` 通过 `valid_pe_db_rows` 在日线拉取时顺带预热单日无冲突、有效域内的 SQLite `index_valuation`，并将 CSIndex `index-perf` 超时调至 25s），`000016` 完整获得 **3,697 个有效日频 PE**、**2,305 个日度输入（`2017-06-28..2026-12-21`）** 与 **3 折 29 笔非重叠样本外**，全流程耗时同步从 2m08s 降至 ~37s。
   - **缺陷 2（来源归属失真）**：`real_data.rs` 原先对 `index_pe`、`index_erp`、`index_dy_spread` 硬编码 `"csindex"` / `"csindex + 国债"`，导致 `399006`（实际走 `danjuan`）与降级场景均被错标为 `"csindex"`。修复后统一透传实际 `active_source`，并在非 `399006` 发生降级时显式记录 `PE_SOURCE_FALLBACK:*` / `DIVIDEND_SOURCE_FALLBACK:*` 缺口。
   - **缺陷 3（过时说明）**：同步更新 `NOTE_REAL[2]` 以准确描述 `399006` 走 `danjuan` 周频历史/日快照的现状。
3. **科学诚实准入门槛全部守住**：全部 6 只指数 `conclusion_allowed` 均为 **`false`**、`stage_conclusion` 均为 **`None`**，8 项核心阻断（未复权无分红、缺总收益序列、缺 ETF 费用、缺跟踪/折溢价、缺税费/滑点、缺分红、未跨牛熊验证、`HISTORICAL_AVAILABILITY_UNVERIFIED`）无一绕过；`399006` 因无 CSIndex 日频 PE、蛋卷周频仅 516 点（满足 500 样本门槛后仅余 17 个交易日），诚实保持 `InsufficientSample`（`oos=1`）与 `OOS_SAMPLE_INSUFFICIENT`，绝不插值或放宽门槛。

---

## 2. 隔离执行环境与冻结产物指纹

- **执行命令**（完全隔离，不读写真实 `%APPDATA%\ashare-quant`）：
  ```powershell
  $env:APPDATA = "<repo>\src-tauri\target\test-tmp\wf-appdata-v3"
  src-tauri\target\debug\shisui.exe --compass-walkforward --data-dir "<repo>\src-tauri\target\test-tmp\wf-run-2026-12-21-v3"
  ```
- **规则与口径**：
  - `generated_at`：`2026-12-21 20:06:11`（Asia/Shanghai）
  - `rule_version`：`shisui-compass-analysis/2`
  - `price_basis`：`unadjusted_price_only_no_dividends`
  - Walk-Forward 参数：`horizon = 20` 交易日、`sampling_mode = non_overlapping`（`step = 20`）、`split = 3/4`、`fold_count = 3`、`WF_MIN_NON_OVERLAPPING_OOS = 12`、`WF_MIN_STATE_SAMPLES = 5`
- **冻结指纹**：
  - 诊断二进制 `shisui.exe` SHA-256：`952cd3e68ef7c11a109db6fd51262e2d1db34193e3dcc6dadff2c952b3f05b65`
  - 报告文件 `compass_walkforward_report.json` 大小：**98,194 bytes**
  - 报告文件 SHA-256：`d55baf7320b04609de2191950151182890f6b4969f4834e5fbcefd1e3a17f808`
  - `global_gaps`：空（10Y 国债、两融、涨跌家数、AH 溢价、300/500 估值剪刀差全部抓取成功）

---

## 3. 六大核心指数样本外总览

| 指数 | 代表 ETF | 日线源 | 有效日线 | 有效 PE | 日度输入数与区间 | PE / ERP / 股息实际来源 | WF 状态 | 样本外总数 / 已定价 | 样本外区间 | `conclusion_allowed` |
| --- | --- | --- | ---: | ---: | --- | --- | --- | ---: | --- | --- |
| `000300` 沪深300 | `510300` | `csindex→sina→tencent` | 2,505 | 3,696 | 2,305 (`2017-06-27..2026-12-21`) | `csindex` / `csindex + 国债` / `csindex` | `available` | 29 / 28 | `2024-08-05..2026-11-27` | **`false`** (8 阻断) |
| `000016` 上证50 | `510050` | `csindex→sina→tencent` | 2,505 | 3,697 | 2,305 (`2017-06-28..2026-12-21`) | `csindex` / `csindex + 国债` / `csindex` | `available` | 29 / 28 | `2024-08-05..2026-11-27` | **`false`** (9 阻断) |
| `000905` 中证500 | `510500` | `csindex→sina→tencent` | 2,505 | 3,697 | 2,305 (`2017-06-28..2026-12-21`) | `csindex` / `csindex + 国债` / `csindex` | `available` | 29 / 28 | `2024-08-05..2026-11-27` | **`false`** (9 阻断) |
| `399006` 创业板 | `159915` | `sina→tencent` | 2,505 | 516 | 17 (`2026-08-31..2026-12-21`) | `danjuan` / `danjuan + 国债` / `danjuan` | `insufficient_sample` | 1 / 1 | `2026-11-23..2026-11-23` | **`false`** (9 阻断) |
| `000688` 科创50 | `588000` | `sina→tencent` | 1,689 | 1,691 | 1,070 (`2022-07-25..2026-12-21`) | `csindex` / `csindex + 国债` / `csindex` | `available` | 14 / 13 | `2025-11-14..2026-12-10` | **`false`** (8 阻断) |
| `H30269` 红利低波 | `563020` | `csindex` | 2,505 | 3,173 | 2,305 (`2017-06-28..2026-12-21`) | `csindex` / `csindex + 国债` / `csindex` | `available` | 29 / 28 | `2024-08-05..2026-11-27` | **`false`** (8 阻断) |

> 说明：
> - 所有 6 只指数末笔观测均因尚未满 20 个后续交易日自然标记 `FORWARD_WINDOW_INCOMPLETE`（例如 `2026-11-27` 距 `2026-12-21` 不足 20 个交易日），因此 `priced_oos = oos_count - 1`。
> - 全部 6 只指数共享 4 项诚实缺口：`etf_premium_discount:NAV_LAGS_CLOSE`（盘后净值 T+1 滞后）、`index_weighted_roe:NO_FUNDAMENTAL_WEIGHTS`、`index_earnings_growth:NO_FUNDAMENTAL_SERIES`、`index_payout_ratio:NO_DIVIDEND_PAYOUT_SERIES`。
> - `000688` 科创50 因基日与上市时间不足 10 年，额外如实保留 `price_percentile:HISTORY_UNDER_10Y` 与 `index_pb_percentile:SAMPLE_INSUFFICIENT`。

---

## 4. 分状态样本外 20 交易日价格收益分布（未复权、不含分红）

> **声明**：下表仅为未复权价格指数 20 个交易日前瞻涨跌幅的客观统计分布，**未扣管理/托管费、跟踪偏离、折溢价、税费与滑点，未含分红，且历史 PIT 发布时间未核验，不构成任何策略有效性证明或买卖建议**。

| 指数 | 估值状态 (`state`) | 已定价样本 (`n`) | 状态 | 均值 (`mean`) | 中位数 (`median`) | 正收益占比 (`pos`) | 跨折达标折数 / 正中位数折数 |
| --- | --- | ---: | --- | ---: | ---: | ---: | --- |
| `000300` 沪深300 | `undervalued` | 7 | `available` | +6.05% | +2.79% | 85.7% | 0 折达标（单折均 <5） |
| `000300` 沪深300 | `fair` | 10 | `available` | -0.75% | +1.25% | 60.0% | 1 折达标 / 0 折正中位数（-0.51%） |
| `000300` 沪深300 | `overvalued` | 11 | `available` | -0.96% | -1.49% | 45.5% | 2 折达标 / 0 折正中位数（-1.31%） |
| `000016` 上证50 | `undervalued` | 2 | `insufficient_sample` | — | — | — | 单态 <5 仅报计数 |
| `000016` 上证50 | `fair` | 14 | `available` | +0.28% | +0.42% | 57.1% | 1 折达标 / 0 折正中位数（-0.67%） |
| `000016` 上证50 | `overvalued` | 12 | `available` | -0.38% | -0.52% | 41.7% | 2 折达标 / 0 折正中位数（-0.52%） |
| `000905` 中证500 | `undervalued` | 2 | `insufficient_sample` | — | — | — | 单态 <5 仅报计数 |
| `000905` 中证500 | `fair` | 12 | `available` | +2.01% | +2.84% | 66.7% | 1 折达标 / 1 折正中位数（+1.44%） |
| `000905` 中证500 | `overvalued` | 14 | `available` | -0.38% | -0.68% | 50.0% | 2 折达标 / 1 折正中位数（-0.68%） |
| `000688` 科创50 | `overvalued` | 13 | `available` | +0.61% | -0.91% | 46.2% | 2 折达标 / 1 折正中位数（-0.41%） |
| `H30269` 红利低波 | `fair` | 18 | `available` | +1.03% | +0.85% | 66.7% | 2 折达标 / 2 折正中位数（+1.22%） |
| `H30269` 红利低波 | `overvalued` | 10 | `available` | -0.42% | -0.97% | 40.0% | 1 折达标 / 0 折正中位数（-0.97%） |
| `399006` 创业板 | 全部状态 | 1 | `insufficient_sample` | — | — | — | `OOS_SAMPLE_INSUFFICIENT`（总样本 1 < 12） |

### 4.1 三折扩展窗口区间明细

- `000300` / `000016` / `000905` / `H30269`（`split_index = 1728`，3 折扩展）：
  - Fold #1：`train_end = 1728`，OOS `2024-08-05..2025-05-08`（10 笔 / 10 已定价）
  - Fold #2：`train_end = 1928`，OOS `2025-06-06..2026-03-05`（10 笔 / 10 已定价）
  - Fold #3：`train_end = 2128`，OOS `2026-04-02..2026-11-27`（9 笔 / 8 已定价）
- `000688` 科创50（`split_index = 802`，3 折扩展）：
  - Fold #1：`train_end = 802`，OOS `2025-11-14..2026-03-18`（5 笔 / 5 已定价）
  - Fold #2：`train_end = 902`，OOS `2026-04-16..2026-08-12`（5 笔 / 5 已定价）
  - Fold #3：`train_end = 1002`，OOS `2026-09-09..2026-12-10`（4 笔 / 3 已定价）

---

## 5. 阻断项与局限性（为什么 `conclusion_allowed` 必须维持 `false`）

1. **8 项基础阻断全部生效**（6 指数无一例外）：
   - `PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS`
   - `TOTAL_RETURN_SERIES_MISSING`
   - `ETF_FEES_MISSING`
   - `TRACKING_AND_PREMIUM_MISSING`
   - `TAXES_AND_SLIPPAGE_MISSING`
   - `DIVIDENDS_MISSING`
   - `BULL_BEAR_REGIMES_NOT_TESTED`
   - `HISTORICAL_AVAILABILITY_UNVERIFIED`
2. **指数级额外阻断**：
   - `000016`、`000905`：额外含 `STATE_SAMPLE_INSUFFICIENT`（`undervalued` 仅 2 笔 < 5）。
   - `399006`：额外含 `OOS_SAMPLE_INSUFFICIENT`（蛋卷 PE 为周频 516 点，仅最近 17 个交易日满足 10 年 ≥500 样本门槛，OOS 仅 1 笔 < 12）。
3. **单周期时间偏差警告**：本次可用样本外区间集中在 `2024-08..2026-11`（约 2.3 年），`000688` 更短（约 1 年，全期均落入 `overvalued`），尚未覆盖完整多轮牛熊周期，不能外推为长期策略收益。
4. **未关闭的关联缺口**：
   - `B-07`（真实 PIT 历史发布时间 `published_at` 核验）与 `A-09`（国证 399006/399673 官方日频估值覆盖）仍保持开放；本报告仅收口 `A-03`（1.4.0 真实数据样本外诊断报告与口径冻结），不提前宣称策略有效或全历史 PIT 完整。

---

## 6. 回归测试与门禁结果

- 新增 2 项隔离单元测试（无网络、无真实 APPDATA）：
  1. `core::compass::analysis::real_data::tests::pe_and_erp_sources_reflect_actual_provider_including_danjuan_and_fallback`
  2. `core::data::kline::intraday_headroom_tests::valid_pe_db_rows_keeps_clean_days_and_rejects_conflicts_or_sentinels`
- 隔离 `$env:APPDATA` 全量门禁 `scripts/test.ps1 -Smoke`：全部通过（`TEST_OK` / `SMOKE_OK`）：
  - `check_versions.ps1`、`CARGO_PROFILE_GUARDS_OK`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、7 项安装器自检 + `PATH_GUARD_OK`
  - `cargo clippy --offline --locked --all-targets -- -D warnings`：0 警告
  - Rust 单测：`shisui` **600 passed / 0 failed / 1 ignored** + `shisui-setup-helper` **16 passed / 0 failed**（合计 **616 passed / 0 failed / 1 ignored**）
  - Node 前端测试：11 项 `node --check` + 10 个套件合计 **216 passed / 0 failed**
  - 运行入口冒烟：`SMOKE_EXE` SHA-256 `650ba263f12dca5c41483db2975515059ea40fc9c57b86ea9ae73c6a640ad6ae`，全项探针通过（含 `COMPASS_NOT_RUN_OK`/`COMPASS_INVALID_OK`/`COMPASS_LEGACY_INVALID_OK`/`COMPASS_VALID_OK` 与 `SERVE_STOPPED_REFUSED_OK`/`SERVE_RESTART_OLD_TOKEN_401_OK`/`SERVE_RESTART_RECOVERY_OK`）
- 临时诊断目录 `src-tauri/target/test-tmp/*` 已于提交前清理，不提交二进制或原始缓存文件。
