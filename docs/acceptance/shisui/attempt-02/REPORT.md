# 拾穗 · 实施自测报告（attempt-02：市场证据与旧算法纠偏 1.2.13）

- 实施日期：2026-11-18
- 起点：v1.2.12，`94c2f79f3a1c2b7bd82b671a5861ad52be5c1502`（开工时已核对 HEAD 与工作区干净）
- 终点：v1.2.13，HEAD 见 §2；工作区提交后干净
- 自评：IMPLEMENTED_WITH_VALIDATION_GAPS（GUI 扩展矩阵与真实网络数据核验存在缺口）

## 1. 范围对照（任务书第一阶段 1.2.13）

| 任务书条目 | 实现 | 状态 |
| --- | --- | --- |
| 1. 独立价值研判模块（规则版本/截至/对象/数值/状态/原因码/来源；真零与缺失分开；桌面与 --report 共用；JS 只展示） | `core/valuation.rs`（`MarketReview`）；`data.rs` 将 `review` 放入快照；`report.rs`/`app.js` 消费；`research-model.js` 改为纯展示映射（`researchModel` 透传 review，测试断言「徽标/摘要/PE 行必须来自后端」） | ✅ |
| 2. PE 分位各算各的 + 窗口/样本/并列/分档/不足未知/点位仅背景 | `valuation::pe_assess`（5 自然年窗口、≥500 样本、并列 0.5 计、≤30%/≥70% 分档、stale 不出分档）；测试覆盖 10%/95% 等价反例（升/降序构造）、499 样本、17 天过期、未来/零/负/NaN 过滤、窗口截断 1827 | ✅ |
| 3. 股息率差与盈利收益率差（同标的同币种同口径同日；最近共同日期标注；历史不足只给数值） | `valuation::dividend_spread / earnings_spread`（同日交集、域值过滤、<250 不给分位）；任务书数值反例（+0.5 / +7.5）入测试 | ✅ |
| 3.（续）两融/家数/量能/风格差各自展示；同源技术指标不充当估值证据 | review.market 观察各自独立；技术观察归属 `signals.rs`，在 UI/日报/AI 中与估值证据分列 | ✅ |
| 4. 技术观察化；移除总览/持仓/日报/规则回退/AI 默认输出的加减仓与固定百分比 | `signals.rs` 重写（无 verdict/score）；`report.rs`/`app.js` 全面改造；`positionReference`/评分删除；AI 系统提示重写（禁止新增规则/数据/指令）；AI 未配置时回退为事实摘要 | ✅ |

第二阶段（1.2.14）与第三阶段见 attempt-03 与本文件 §6。

## 2. 提交与版本

- 本次提交：见 `git log`（本报告随实现提交一起落库）；版本 1.2.13（Cargo/tauri.conf/setup.nsi 一致，check_versions OK）。
- review_head：本提交（含 docs/rules、attempt-02 报告）。

## 3. 最低验收对照（任务书）

| 验收项 | 结果 |
| --- | --- |
| PE 缺失但价格大跌/放量/RSI 超卖 → 估值仍未知；任何渠道不出现加仓 | ✅ `review_pe_missing_keeps_valuation_unknown_and_no_directives`（Rust）+ 前端 `no directional verdicts anywhere`（对 summary/badge/观察/冲突/PE/价差句全量断言）+ 日报渲染 `render_never_contains_directional_verdicts` |
| PE 第 10/95 百分位 → 低位/高位；情绪与估值冲突时两条事实都保留 | ✅ `pe_percentile_low_mid_high_bands`；`build_review_marks_conflicts_and_keeps_both_facts`（冰点×高位、偏热×低位双反例） |
| 错指数/日期错配/旧缓存/重复冲突日期/未来披露/单位误填 → 不得生成有效估值或股债差；周末显示最近有效交易日 | ✅ 价差强制同日交集（`NO_COMMON_DATE`）；未来日期剔除；过期 → `stale` 不出分档；域外值（股息率 300%、0 值）过滤并区分「域外数值」与「空序列」原因；同日重复以后写为准；周末由 `date ≤ eval` 自然止于最近交易日。**错指数**层面由 1.2.14 的 ETF 映射治理（本阶段 PE 只对三大宽基指数自算，不涉及基金套用） |
| 高股息但现金流不足 / 同指数两只 ETF / 纪律未确认不被技术分盖过 | 属 1.2.14（技术分已移除，盖过机制不复存在；1.2.14 再补组合与纪律缺口呈现） |
| 相同冻结快照下 Rust/返回/前端/日报 结论日期状态原因码一致 | ✅ 同一 `MarketReview` 序列化后直接进 Tauri 返回与日报；前端测试断言透传不变；**用生产代码反例**：`valuation.rs` tests（15 条）+ `report.rs` 渲染测试（合成快照）|
| 纳入 scripts/test.ps1 与 CI | ✅（已有管线覆盖 Rust+前端全部测试；无新增独立脚本） |

## 4. 测试命令与结果

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Users\31948\.dsh\tools\node-shim\node.cmd"` → **TEST_OK**

- Rust：**125 passed / 0 failed / 1 ignored**（新增 valuation 15 条 + report 重写测试 + signals 观察测试；signals 旧 verdict 测试随重写移除/改造，理由：旧接口已不存在）
- 前端：holdings-model 25、research-model 8（重写）、view-guard 7，共 **40 passed**
- clippy `-D warnings` 通过（修复 5 处：未用导入、类型复杂度别名、单字符 push）

## 5. 证据分类

- STATIC：规则文档、版本一致性、clippy、JS 语法
- UNIT：上述 Rust/Node 测试（合成数据，无 mock 网络）
- INTEGRATION：数据层串联（fetch_market → review → 快照序列化）随 cargo test 编译与 store/report 单测覆盖；真实网络拉取的估值序列未在本次断言（依赖外部站点，属 UI_REAL/真实数据缺口）
- UI_REAL：NOT_RUN（本 attempt 未跑 GUI；1.2.12 attempt-01 的 GUI 流程已验证工作台骨架，本阶段页面结构变更后需在新 attempt 补截图）
- INSTALL_REAL：NOT_RUN（未发布安装包）

## 6. 已知限制与后续

- 评估日=本地日历日：节假日感知（已完成交易日集合）依赖数据本身；「过期」阈值 6 个日历日为实验参数（跨春节等长假会误判过期，届时以状态呈现，不出结论——安全方向）。
- 股息率序列仅近 20 个交易日 → 股息率差常态性「只给数值」；盈利收益率差在共同日期 ≥250 时给分位。
- AI 解读为外部服务：本次未用真实 AI Key 验证（约束），仅本地回退路径。
- 第三阶段（事件证据、确定性回放）NOT_RUN，计划另起 patch，数据接入单独评估。
