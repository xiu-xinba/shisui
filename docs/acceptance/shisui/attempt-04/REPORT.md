# 拾穗 · 实施自测报告（attempt-04：缺口补齐 1.2.15）

- 实施日期：2026-11-18
- 起点：v1.2.14（`faa4144`，开工已核对 HEAD/工作区）
- 终点：v1.2.15（`ade5dcb`）；工作区提交后干净
- 自评：IMPLEMENTED_WITH_VALIDATION_GAPS（剩余缺口收窄至：底层质量分项与第三阶段，均依赖数据接入）

## 1. 对 attempt-03 缺口的补齐

| 缺口 | 补齐方式 | 状态 |
| --- | --- | --- |
| 9 条 ETF 映射 `verified=false` 未人工核验 | **在线复核**：逐条抓取东方财富基金档案「基本概况」页（`fundf10.eastmoney.com/jbgk_<代码>.html`，转载基金合同/招募说明书公开信息），提取「跟踪标的」与费率；`verified=true`、`verified_at=2026-11-18`、`source_url` 逐条入库；发现并纠正 518880 跟踪标的为「黄金现货 Au99.99（非指数）」 | ✅（核验证据：/tmp/etf-verify/*.html + verify.json 提取记录；原始证据文件未入库，路径与摘要在 §5） |
| ETF 费用未接入 | 登记条目新增 `management_fee`/`custody_fee`（每年，来自基金档案页）并随 `get_etf_metrics` 输出到持仓详情 | ✅（申购/赎回档位费未入包，NOT_RUN） |
| 折溢价/净值/跟踪偏离与误差未接入 | `core/etf_metrics.rs`（MR-ETF-02/03）：净值序列=基金档案 pingzhongdata 接口（`Data_netWorthTrend`，未复权单位净值+分红标记，当日缓存 20MB 上限）；折溢价=**同日**收盘/净值−1（T+1 发布无同日数据→missing）；跟踪偏离=净值收益−价格指数收益累计（60 共同日）、误差=日差年化标准差；分红日检测并标注口径影响；新命令 `get_etf_metrics` + 持仓详情「ETF 核验」块 | ✅（真实端点连通已实测：510300 净值序列 3533 点可解析） |
| 底层质量分项（盈利/现金流/资本回报/分红可持续/回购稀释/集中度/治理） | **仍 NOT_RUN**：需历史成分、权重与披露时间数据（第三阶段），无免费可靠源；本阶段不做任何代填 | NOT_RUN |
| GUI 实机截图（市场证据/组合审阅/纪律卡/ETF 详情） | 见 §4（attempt-01 流程复用，隔离 APPDATA + 独立 WebView2 目录） | ✅/部分 |
| AI Key 真实验证 | **保持 NOT_RUN**：任务约束「不使用真实 AI Key 作测试」且不调用产生费用的服务；本地回退路径已有测试 | NOT_RUN（约束性） |

## 2. 版本与提交

- v1.2.15（`ade5dcb`）；check_versions OK；`review_head` = 该提交。

## 3. 测试命令与结果

`scripts/test.ps1 -NodePath ...` → **TEST_OK**

- Rust：**140 passed / 0 failed / 1 ignored**（etf_metrics 6 条：解析/折溢价同日与缺失/跟踪偏离误差/分红标注/共同日不足）
- 前端：40 passed；clippy `-D warnings` 通过

## 4. GUI 实机验证（UI_REAL）

环境：release 1.2.15，隔离 `APPDATA=%TEMP%\shisui-gui-env-empty`（合成 8 行持仓：重复代码/空代码/零份额/黄金ETF）+ 独立 WebView2 目录（每次启动前删除）；窗口客户区 1280×851。截图见 `evidence/`（进入 Git）：

| 截图 | 内容与结果 |
| --- | --- |
| `ui-real-07-overview-evidence-1215.png` | 总览「市场证据」卡：规则徽章 shisui-market-review/1、真实 PE 分位 68%/62%/94%、股债差 +1.44/+6.05、冲突标注「情绪冰点与 PE 历史高位并存…均保留」 ✅ |
| `ui-real-08-holdings-pf-review-1215.png` | 持仓页「组合审阅」卡：同指数暴露（上证红利 22.1%/中证500 21.6%/沪深300 17.4%/科创50 17.0%/创业板指 12.0%，含「经由」基金代码）、覆盖分母 2.33 万、研究优先状态=未达成+复核项（2 只映射待核验/未登记） ✅ |
| `ui-real-10-research-rules-1215.png` | 研判页：规则徽章、观察 4 条·冲突 1 条、估值证据页签（PE 分位/股债差双口径、历史不足只给数值说明） ✅ |
| `ui-real-11-checklist-1215.png` | 观察清单：每条观察带状态/原因码（22.2·可用·OK 等） ✅ |
| `ui-real-12-discipline-card-1215.png` | 「资金纪律确认」卡：四项三态（未确认）+逐项确认按钮 ✅ |
| `debug-research-error.png` | 渲染异常陷阱（fmtPctOrNull 未定义），修复后消除；陷阱保留为 release 诊断手段 ✅ |
| `ui-real-13-detail-etf-verify-1215.png` | 持仓详情「ETF 核验」块（**真实数据**）：绑定指数 000300、核验来源链接+复核日期、管理/托管费 0.15%/0.05%、成立来分红、**同日折溢价 −0.23%（收盘 4.042/净值 4.0513，2026-11-17）**、**跟踪偏离 +0.57%（60 共同日）与年化误差 0.22%**、口径说明（价格指数不含成份股分红/净值未复权/日期可对齐才计算） ✅ |

GUI 过程中发现并修复的缺陷：
1. `rsValuation` 中 `fmtPctOrNull` 未加 `RM.` 前缀 → ReferenceError 导致研判页空白；已修复并在 `renderResearch` 加 try/catch 错误陷阱（release 下把异常栈渲染进页面）。
2. `loadDiscipline()` 原写在 `rsChecklist` 的 `return` 之后（不可达）→ 纪律卡永远停留在「读取确认状态…」；调用移至 `renderResearch` 的 DOM 写入后。
3. `get_etf_metrics` 用 `sina_symbol("000300")` → 得到 `sz000300`（不存在）→ "sina kline 非数组"；新增 `store::index_symbol`（000xxx→sh、399xxx→sz，含测试）。
4. 确认按钮文字换行 → `white-space:nowrap`。
5. 一次 `sina kline` 瞬时失败被 UI 如实显示为「读取失败」（错误传播正常）；重试即恢复。

## 5. 证据与产物

- 核验原始页：`/tmp/etf-verify/jbgk_*.html`（9 个，52–49KB）与提取结果 `verify.json`——**未入库**（本地证据目录），摘要见 `verify.json` 内容与本报告 §1 表。
- 折溢价/跟踪数据在应用内为运行时拉取（当日缓存），无静态样本入库；接口连通性实测记录：510300 `Data_netWorthTrend` 3533 点（2026-11-18）。
- `netWorthTrend` 接口依赖东方财富域名；若未来失效，折溢价/跟踪指标按 `missing/NO_COMMON_DATE` 呈现，不影响其他证据。

## 6. NOT_RUN 汇总（更新后）

- 底层质量分项（第三阶段数据接入）
- 第三阶段事件证据/确定性回放/样本外验证
- AI Key 真实调用（约束性）
- 申购/赎回档位费明细
- 总览/持仓浅色主题截图（attempt-01 已有深浅色样本；本轮深色为主）

## 7. 复验指引

```powershell
# 全量测试
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "<node.exe>"
# 折溢价/跟踪数据连通性（应用内）：持仓 → 点行 → 详情「ETF 核验」块
# GUI：APPDATA=<临时目录> + WEBVIEW2_USER_DATA_FOLDER=<临时目录>（每次删）运行 target\release\shisui.exe
```
