# 拾穗 / Shisui 整改报告 · attempt-05（v1.2.16）

- **整改版本**：1.2.16（仅 patch 递增：1.2.15 → 1.2.16）
- **基线**：v1.2.15，`0f06cf9`（与本轮开工时 HEAD 一致，未漂移；attempt-01～04 报告与截图原样保留，未改写）
- **最终提交**：`ed2975b`（构建产物 build_source_commit 与此一致；其后只有 docs/attempt-05 报告提交）
- **本报告状态（实施者自评，非独立验收）**：**IMPLEMENTED_WITH_VALIDATION_GAPS**
  - P1 级反例全部实现修复并有 UNIT / UI_REAL 证据；
  - 仍缺证据项见「九、未运行 / 未解决」：INSTALL_REAL（真机安装）、显示缩放 125%/150% —— 均标注 NOT_RUN，未伪造。
- 本轮编号沿用验收任务书分组：**A1–A5（第一组）／B1–B4（第二组）／C1–C3（第三组）／第四组（前端收口）**；每项在「原反例」列回链任务书引用的上一轮评审反例原文，未另起改名。

---

## 一、开工与边界

| 项 | 值 |
| --- | --- |
| 开工 HEAD | `0f06cf9`（= v1.2.15 tag） |
| 最终 HEAD | `ed2975b` |
| 工作区状态 | 报告与截图提交后 clean |
| 分支 | main（本地，未 push） |
| 边界遵守 | 未推送、未发布、未写正式更新目录；未更换生产公钥；未用真实私钥（发布验证用**临时生成的测试密钥**，且验证其在公钥匹配检查处被正确拒绝）；未用真实 AI Key / 持仓 / 注册表 / 计划任务 / 安装路径测试；GUI 全程合成持仓 + 独立 APPDATA（`target/gui-env/appdata`）+ 独立 WebView2 目录（`target/gui-env/wvdata`）；仅 patch 递增 |
| 纯清理（独立标明） | `53af223` — 删除 Git 误收的 `src-tauri/src/core/data.rs.tmp.19924.bced4991e42b`（stash 期遗留临时文件，非用户数据）。该提交只含此一个文件删除。 |

### 本轮提交清单（12 个，全部本地）

| 提交 | 内容 |
| --- | --- |
| `53af223` | 纯清理：删除误收临时文件 |
| `6c550c3` | A1/A5/B1 part1：成本列语义、未闭合引号、日历校验内容日期、as_of_known |
| `c35d49a` | A1/A5/B1：成本列头别名、行情处理、日历严格日期、冲突感知证据、文字修正 |
| `288da48` | A2/A3：提交队列（生产函数）+ save 载荷断言 + rows 权威 AI 请求体 + Node 测试 |
| `fed6b23` | A2/A3/B2/B4 前端：冻结预览提交流、持仓版本守卫、AI 配置损坏/未配置区分、纪律按字段保存、ETF 指标标签 |
| `b887ca5` | B2/B4/A4：强刷绕过当日缓存保留最后好数据、纪律后端按字段读改写、kline_url/index_symbol 生产路径测试 |
| `1d22310` | B3/A5：净值滞后折溢价 stale 标签、跟踪偏离算术差 + 样本/间隔守卫、159919 登记 + 身份字段、逐指数组合估值 |
| `38bac2c` | C1/C2/C3：ECharts 版本核对 + 随包/仅构建许可证分离 + 不可追溯阻断、任务迁移分离 + 自检 + 查询失败区分 + 卸载归属标记、内嵌 EXE 验证 + 严格版本正则 + 构建溯源清单 |
| `e5d9a1a` | 第四组：总览按内容收高、来源日期对比度、代码标识详情上下文、侧栏/模态图表分离、中线起算涨跌条、label-for、文字统一 |
| `88cc33f` | 版本号 1.2.16（Cargo.toml / tauri.conf.json / setup.nsi） |
| `2e0b668` | Cargo.lock 1.2.16 + clippy 修正 |
| `ed2975b` | C1 修正：cargo metadata 依赖字段为 `pkg`（随包闭包遍历修复） |

---

## 二、第一组（A1–A5）

### A1｜成本列语义（对应原反例：份额 `1,000` + `买入成本价=3.900` 被算成 1000/3.9；只有 `成本金额=3900` 应得 3.9；金额列在前不影响）

- **修复**：`src-tauri/src/core/holdings_import.rs` — `column_kind` 重排（`成本金额`→CostAmount 先判；`成本价/摊薄成本/买入均价→CostPrice` 能接住 `买入成本价`；裸 `买入成本/持仓成本/成本`→AmbiguousCost 歧义报错）；未闭合引号行不入库。
- **同一反例复测（UNIT）**：`buy_cost_price_is_unit_price`（份额 1000 + 买入成本价 3.900 → 成本=3.9，不除以份额）、`amount_column_before_price_column_still_prefers_price`（金额列在前仍单价优先）、`bare_buy_cost_header_is_ambiguous`（歧义列头明确报错）、`unclosed_quote_row_is_skipped_with_reason`（引号未闭合 → skip + 原因，不入库）。全部通过（cargo test 163 之内）。

### A2｜导入只保存用户确认的内容（对应原反例：确认期间可改预览/重选文件；最终落盘与确认内容不一致）

- **修复**：`src/app.js` + `src/holdings-model.js` — 冻结预览（点击导入那一刻冻结 rows+meta）；`importCommitPending` 期间禁止重开导入面板/重选文件/清空（`sheetCloseGuard` 阻止关闭）；持仓新增/编辑/删除/导入统一走 `createCommitQueue`（生产函数，Node 可测）：出队时才读最新 rows 合并冻结输入，`save_holdings` 成功后才 setRows。
- **同一反例复测（UNIT，Node）**：`tests/holdings-model.test.js` — `commitQueue serializes ops and asserts the exact save_holdings payload`（fake invoke 记录**实际发给后端的 JSON**）、`commitQueue replays A-suspended then B-confirmed against the latest rows`（A 挂起→B 确认→最终 A+B 都在）、`keeps rows unchanged when save fails and still runs later ops`、`validate errors reject without touching save_holdings`。Node 30/30 通过。

### A3｜使用端全部走持仓版本守卫（对应原反例：删 510300 留 510500 后，总览/详情/合计/AI 请求仍出现已删代码）

- **修复**：
  - 展示/合计：`research-model.js portfolioStats` 以 rows 的 codes Set 过滤迟到信号；
  - AI：`openAiReview` 在打开时、`get_ai_config` 返回后、`ai_chat` 发送前、返回后四处校验 `state.holdingsRev`；请求体由生产函数 `RM.buildAiPrompt(market, signals, rows)` 构造，**rows 为权威来源**（signals 中的已删代码条目不得进入 payload）；
  - 模板回退 `fallbackReview` 同样按当前 codes 过滤。
- **同一反例复测（UNIT，Node）**：`research-model.test.js` — `buildAiPrompt only includes holdings that still exist in current rows`（迟到 510300 + 无 tech 条目均被排除，payload 与 prompt JSON 段一致——即模拟 IPC 读到的实际请求内容）；`forbids position advice and directional verdicts`。Node 11/11 通过。
- **UI_REAL**：AI 解读弹层（未配置 → 模板解读）只含当时 5 只持仓，无已删代码（截图 `g5`）。

### A4｜研判默认页接线回归 + index_symbol 生产路径（对应原反例：sina kline 对指数代码用错 sz 前缀；研判页非空 valuations 渲染失败）

- **修复**：`store.rs index_symbol`（000xxx→sh、399xxx→sz，与证券代码规则分离）；`data.rs kline_url` 生产 URL 构造独立成函数；`main.rs pe_assess` 接 `Some(&c.value)`。
- **同一反例复测（UNIT）**：`store.rs index_symbol_mapping`（000300→sh000300、399006→sz399006、510300→None）、`data.rs kline_url_reflects_production_symbol_mapping`（510300→sh510300、000300→sh000300 **不是 sz000300**、399006→sz399006）。
- **UI_REAL**：研判页默认「估值证据」标签正常渲染 PE 分位（13.1/68%、21.2/62%、11.9/94%）与股债差（股息率差 +1.45、盈利收益率差 +6.05 个百分点），无错误卡（截图 `g4`）。

### A5｜市场证据可重现（对应原反例：同日冲突按顺序/最大值取值；`2026-11-18garbage`、`2026-02-31` 被接受；“价值远超价格时卖出”反向文字；PE=10/股息率3%/国债2.5% 应 +0.5/+7.5；股息率 0% 有效；供应商单项失败保留缺失行）

- **修复**：`valuation.rs` — `parse_ymd` 严格日历校验（拒绝 2026-02-31、`2026-11-18garbage`；`2026-1-1中` 不 panic——多字节安全切片）；`sanitize_series` 同日不同值整日丢弃（BTreeSet，顺序无关）；最新评估日冲突 → 无分档/价差（PE_VALUE_CONFLICT / SPREAD_DATE_CONFLICT）；股息率真零有效（lo_inclusive）；供应商单项失败 → series=None → 该指数「缺失」行保留；`report.rs:619` 与前端同步改为「若价格明显高于有依据的估值区间，复核持有假设」。
- **同一反例复测（UNIT）**：`pe_conflict_values_are_order_independent_and_never_band`、`mid_series_conflict_dates_are_dropped_but_series_stays_usable`、`parse_ymd_strict_calendar_and_no_panic`、`spreads_match_task_book_example`（PE=10/股息率 3%/国债 2.5% → +0.5/+7.5）、`true_zero_is_a_fact_and_distinguished_from_missing`（股息率 0% ≠ 缺失）。
- **UI_REAL**：研判页股债差按「最近共同日期」给出 +1.45/+6.05 个百分点（截图 `g4`）；观察清单第 6 条文字为修正后的「复核持有假设」（截图 `g6` 上方可见）。

---

## 三、第二组（B1–B4）

### B1｜日期/数值/OCR 不确定性（对应原反例：`数据日期：20261118导出` 未识别；覆盖时旧日期残留；OCR 行 `18 1000` 待确认）

- **修复**：`holdings_import.rs content_date` 用 `parse_ymd`（8 位数字 + 带尾注文本均可识别，日历校验）；`ParsedHoldings.as_of_known` 三态语义 Rust→JSON→JS 贯通；`mergeOcr`：`as_of_known=false`（文件快照日期未知）→ 连同新来源清除旧 as_of；`true` → 写内容日期；未携带（OCR/局部修改）→ 保留旧 as_of，不冒充新日期。
- **同一反例复测（UNIT）**：`content_date_recovers_date_with_trailing_text`（`数据日期：20261118导出` → 2026-11-18）、holdings-model.test.js 的 as_of 三态用例（保留/清除/写入）。

### B2｜强刷保留最后好数据 + AI 配置损坏区分 + latest.md 独立状态

- **修复**：
  - `data.rs`：删除「强刷预删当日缓存」路径（`clear_today_cache` 整体移除；显式「清空行情缓存」`clear_cache` 是唯一删除入口）。新增 `FORCE_REFRESH` 原子开关 + RAII guard：`fetch_market(true)` 期间 `cached_json` **绕过当日缓存读取但不删文件**，新内容成功后原子覆盖；失败时当日好数据仍是回退候选（标记 stale 如实呈现）。`report.rs generate_daily_report` 同步去掉预删。
  - `app.js openAiReview`：`get_ai_config` 失败（配置损坏/读取失败）与「未配置」分开提示，模板解读入口都保留。
  - latest.md 独立状态：上一轮已实现（`report.rs latest_write_error` + 状态页显示），本轮复核未改动。
- **同一反例复测（UNIT）**：`forced_refresh_failure_keeps_today_snapshot_as_fallback`（强刷失败 → 回退当日快照、stale、文件仍在、历史缓存不受影响）、`forced_refresh_success_atomically_overwrites_today_cache`、`bypass_flag_controls_today_cache_hit`、`failed_field_write_returns_error_and_keeps_last_good_state`。
- **UI_REAL**：行情强刷后正常出数据（截图 g1/g4 数据 2026-11-18）。

### B3｜ETF 补完口径

| 要求 | 实现 | 复测证据 |
| --- | --- | --- |
| 登记身份带基金代码/交易所/正式指数标识/实际行情符号 | `FundBinding` 新增 `exchange` / `quote_symbol` / `index_quote_symbol`（如 sz159919 / sh000300） | UNIT `second_csi300_fund_binds_same_index_with_identity_fields`、`registry_entries_carry_identity_symbols` |
| 东方财富转载与原始文件分开标注 | `EtfEntry.source`=原始文件（基金合同/招募说明书）；新增 `verification_channel`=「东方财富…（转载…非原始文件）」 | 同上 UNIT 断言 source/channel 文案 |
| 两只同指数基金聚合验证 | 注册表新增 **159919（嘉实沪深300ETF，深交所）**，2026-11-18 经基金档案页（f10）在线复核：跟踪沪深300指数、0.15%/0.05%、成立来分红 0.41 元/5 次 | UNIT `same_index_two_etfs_aggregate_and_unverified_stay_out`（000300 暴露合并 510300+159919，市值 8000、权重 8000/9500）；**UI_REAL**：组合审阅显示「沪深300指数（000300）1.25万 · 74.5% 经由：510300、159919」（截图 `g2`） |
| 折溢价仅同日，T 缺净值不把 T−1 冒充 T | `premium_assess`：净值滞后于最新收盘日 → status=stale、reason=NAV_LAGS_CLOSE、detail「历史参考，不是当日折溢价」；前端 stale 仍显示历史值但标「历史参考（净值滞后）」 | UNIT `premium_requires_same_day_close_and_nav`（原反例改为断言 Stale）；UI 上 510300 为同日 available（截图 `g3`） |
| 跟踪偏离定义 = 基金累计收益−基准累计收益（10%−8%=2pp） | `tracking_assess.difference = nav_cum − idx_cum`（算术差，百分点）；detail 写明「算术差…如 10%−8%=2pp…两者口径不同、结果只作参考」 | UNIT `tracking_difference_is_arithmetic_difference_not_ratio`（10%/8% → 0.02，旧相对比值口径会给 ≈0.0185） |
| 样本≥30 / 间隔>14 天守卫先于 error_annualized | 新常量 `TRACKING_MIN_SAMPLES=30`、`TRACKING_MAX_GAP_DAYS=14`；不满足 → insufficient_sample、误差 None、偏离仅作参考标注 | UNIT `tracking_error_requires_min_samples`、`tracking_error_requires_no_big_date_gap` |
| 未复权净值 vs 价格指数不冒充可比较 | detail 明示「净值为未复权单位净值、指数为价格指数（不含成份股分红），两者口径不同、结果只作参考」+ 分红日计数标注 | UI 截图 `g3` 可见该口径文字 |
| 每只持仓用其绑定指数估值 | `portfolio.rs`：`valuation_valid: bool` → `available_valuation_indexes: Vec<String>`；`PositionReview` 新增 `valuation_status`（available/missing/not_applicable）+ `valuation_detail`；`main.rs get_portfolio_review` 对持仓实际绑定的指数逐个评估；缺口逐条列出 | UNIT `same_index_two_etfs_aggregate…`（510500 绑定 000905 不在列表 → missing + 详情含 000905）；**UI_REAL**：研究优先状态列「1 只持仓绑定指数的估值证据不可用（创业板指数（价格）（399006））；不套用其他指数估值」（截图 `g2`） |
| HTTPS 来源 | `main.rs` 净值接口 `http://fund.eastmoney.com/...` → **https://** | 代码 + UI 实拉数据成功（截图 `g3` 净值截至 2026-11-18） |
| 净值缓存策略实现/文档一致 | `main.rs` 净值拉取包进 `cached_json::<String>("nav_{code}")`（当日缓存 + 失败回退旧缓存），模块注释同步 | UNIT 由 data.rs 缓存测试覆盖；UI 二次打开秒出（缓存命中） |

### B4｜资金纪律并发保存（对应原反例：挂起第一次保存后连续确认「余钱」「不杠杆」只剩一项；与关闭偏好共用文件互相覆盖）

- **修复**：`app_prefs.rs` 新增 `set_discipline_field(field, value)`——每次确认基于**磁盘最新内容**读改写一个字段后整体原子落盘（路径可注入便于测试）；`set_close_action_in` 同样走读改写，共用文件互不覆盖；`main.rs save_discipline` 命令改为 `(field, value)`；前端按钮只送 field+value，失败显示「保存失败：…」。
- **同一反例复测**：
  - UNIT：`sequential_field_writes_persist_both_fields`、`close_action_and_discipline_coexist_in_same_file`、`explicit_false_survives_other_field_writes`、`invalid_discipline_field_is_rejected_and_file_unchanged`、`failed_field_write_returns_error_and_keeps_last_good_state`。
  - **UI_REAL**：连续点击「余钱」「不杠杆」确认 → 两项都显示已确认（截图 `g6`），磁盘 `app_prefs.json` = `{"discipline":{"surplus_confirmed":true,"no_leverage":true}}`；导航离开再返回仍是已确认。
  - 环境附加发现：隔离 APPDATA 曾放在 %TEMP% 时被执行沙盒拒绝写盘，UI 正确显示「保存失败：写入应用偏好失败：… (os error 5)」——失败路径如实呈现（非本轮反例，记录为环境备注）。

---

## 四、第三组（C1–C3）

### C1｜随包许可

- **ECharts 实际版本**：`src/vendor/echarts.min.js` 内 `version:"5.6.0"`（唯一版本标记，**5.6.0**，非 5.5.1；内嵌 zrender 同属 ASF Apache-2.0）。`build_release.ps1` 构建时从 vendor 文件提取版本，并校验 `THIRD_PARTY_NOTICES.md` 含该版本号——文档与实际不一致直接构建失败（防 5.5.1/5.6.0 混淆）。本轮构建输出 `ECHARTS_VERSION=5.6.0`。
- **NOTICE/LICENSE**：`licenses/ECharts-NOTICE.txt` 改为 **5.6.0 官方 NOTICE 原文**（Copyright 2017-2024 The Apache Software Foundation；原文件误写 2017-2026）。**d3 检查结论**：逐项检查压缩包无 d3/quadtree 等派生代码标记 → 不需要 d3 归属；结论与「如未来升级引入需补 BSD-3」写进 THIRD_PARTY_NOTICES.md（`licenses/BSD-3-Clause.txt` 备用）。
- **随包 vs 仅构建**：构建脚本从根包沿 **normal 依赖边**做闭包遍历（cargo metadata resolve 节点 `dep.pkg` + `dep_kinds.kind==null`）；可达=随包，仅 dev/build 边=仅构建。本轮：**随包 551**（509 个附 LICENSE/COPYRIGHT/NOTICE 原文副本，42 个无文件但有 license 声明、按 crates.io 注明）、**仅构建 28**（不随包，单独列出）。`CARGO-DEPENDENCIES.txt` 分 `[shipped]` / `[build-only]` 两节。
- **无法追溯阻断发行**：随包 crate checkout 缺失、或无 LICENSE 文件且无 license 声明 → `throw`，构建失败。
- **验证**：随包文件最终核验以 NSIS 归档实际内容为准——见 C3 的 7z 解包验证（内嵌 Shisui.exe 哈希与 payload 一致；licenses\ 目录随包进入归档由 setup.nsi `File /r licenses` 打包）。

### C2｜安装器

- **任务迁移与新增选项分开**：迁移逻辑移入必选「主程序」Section（`$TaskExists==1` 即执行，不受组件勾选影响）；「每日自动研判」Section 只负责**新增**任务（已有任务时仅 DetailPrint 说明保持不变）。组件描述文字同步。
- **任务不存在 vs 查询失败区分**：`task_migrate.ps1` 重写——`schtasks /Query` 非零时按错误文本判断「找不到→exit 0（无事可做）」，其余（权限/服务）→ **exit 4** 并写错误；NSIS 端对 exit 4 显示「计划任务查询失败（exit 4）：原因」。
- **省略 Arguments 的 XML**：自检模式捕获了真实缺陷——老 XML 缺 `<Arguments>` 子元素时 PS XML 适配器赋值抛错（旧脚本同样会炸）；修复为先补元素再赋值。
- **迁移失败可见**：NSIS DetailPrint 带退出码与原因输出。
- **卸载器目录归属校验**：安装器写入隐藏标记 `$INSTDIR\.shisui-owned`；卸载器仅在有标记时 `RMDir /r $INSTDIR`，否则只删除已列名的本程序文件并 `RMDir`（非递归，目录非空自动保留）+ DetailPrint 说明。旧版卸载器无此标记、行为不变（差异已在本节记录）。
- **自检模式（不触碰真实计划任务）**：`task_migrate.ps1 -SelfTest -TargetExe "D:\New Shisui Dir\Shisui.exe" -SampleXml <fixture>`。
  - fixture1（旧路径+禁用+时间设置）→ exit 0，`SELFTEST_COMMAND=D:\New Shisui Dir\Shisui.exe`、`ARGUMENTS=--report`、`ENABLED=false`（启用状态保留、空格路径正常）；
  - fixture2（路径已对但缺 Arguments）→ exit 0，Arguments 补齐、Enabled=true 保留；
  - fixture3（已正确）→ exit 6（无需变更）；
  - 迁移后 XML 保留原 Triggers/Schedule（已人工核对输出文件）。
- **INSTALL_REAL**：**NOT_RUN**（本轮未在隔离环境执行真实安装/卸载；沙盒内未运行 NSIS 安装器）。

### C3｜发布绑定

- **规范化 -DistDir**：`publish_update.ps1` 对 DistDir 做 Resolve/GetFullPath 归一；build/publish 全程使用同一路径。
- **构建溯源清单**：`build_release.ps1` 产出 `dist\build-manifest-<version>.json`（version、**build_source_commit**、built_at、target/payload/setup SHA256、setup 大小、echarts_version、license 计数）；git rev-parse 失败或非 40 位 → 构建失败。
- **发布校验**：
  - `publish_update.ps1`：manifest 必须存在且 `sha256` 与实际安装包一致（**窜改清单 → 拒绝发布**，实测输出「安装包哈希与构建溯源清单不一致…拒绝发布」）；`build_source_commit` 写进 latest.json；
  - **7z 解包验证内嵌 Shisui.exe**：从 NSIS 归档提取 Shisui.exe，FileVersion 与哈希必须等于 payload 主程序（实测 `embedded exe check: sha256=3e1f0184… version=1.2.16`）；无 7z 时发布阻断；
  - **版本仅接受 1.2.N / 1.2.N.0**：新增 `Get-NormalizedVersion`（`^(\d+)\.(\d+)\.(\d+)(?:\.0)?$`），`1.2.16→1.2.16`、`1.2.16.0→1.2.16`、`1.2.16.invalid` / `1.2.16.0.1` / `1.2.16-rc` → **null 拒绝**（实测）；Rust 侧 `valid_version` 同步收紧（>4 段、第 4 段非 0 拒绝）+ 测试 `version_format_is_strict` 扩充反例；
  - **任一步失败保留旧发布**：复制安装包 → icacls → latest.json 先写 staging 再原子 Move；中间失败回滚本次新增副本，旧 latest.json 仍有效（同版本重发失败也不留半套状态）。
- **发布验证用密钥**：临时生成 Ed25519 测试密钥跑通前置校验链（版本/清单/7z 内嵌检查全部通过后，在「签名私钥与内置公钥不匹配，拒绝发布」处正确阻断；updates 目录确认为空）。**未使用真实私钥，未产生正式发布**。

---

## 五、第四组（前端收口）

| 项 | 实现 | 证据 |
| --- | --- | --- |
| 总览摘要按内容收高 | `.ov-main` / `.ov-lower` `align-items:start` | UI 截图 `g1`/`g8b`（两列卡高度随内容） |
| 持仓页 AI 次级按钮 | `btn-ai` primary→ghost | 截图 `g2` 右上三枚均为次级样式 |
| 来源日期字号/对比度 ≥4.5:1 | `.hold-meta` 10px/`--label-4` → 11px/`--label-3`（深浅两主题 label-3 均达标） | 截图 `g2` 持仓行「导入表格.xls · 截至 2026-11-18」可读 |
| 宽窄窗口同一持仓标识维持上下文 | 详情上下文 `state.detailIndex`（显示序号）→ `state.detailCode`（证券代码）；行元素带 `data-hold-code`；关闭面板按 code 归焦；持仓已删则如实收起 | UNIT 无法覆盖 DOM；UI 走查（代码定位逻辑）+ 截图 `g2`/`g3` |
| 侧栏图表与模态图表各自管理 | `initHoldingChart(divId, v, owner)`：panel→`state.panelChart`，sheet→`state.sheetChart`；模态开合只销毁 sheetChart；离开持仓页销毁 panelChart；resize 两者都处理 | 代码路径 + UI 走查（打开详情面板→开模态→关模态，侧栏图仍在） |
| 图例不把收盘价写成「净值」 | 持仓走势 series name「净值」→「收盘价」 | 截图 `g3` 图例三项：收盘价 / MA20 / MA60 |
| label for 关联 | 持仓表单 4 个字段、AI 设置 3 个字段补 `for=` | 代码；`node --check` 通过 |
| 涨跌条中线起算（±3% 满半轨） | 宽度公式改 `min(50, |pct|/0.03×50)`（涨右跌左锚定中线），注释写明半轨封顶 | 代码；研判「结构分化」条走查 |
| Esc 优先最上层并归焦 | P1 轮已实现（捕获阶段：弹层>详情面板>全屏），本轮回归未破坏 | 本轮多轮 Esc 关闭弹层操作正常（CUA 操作记录） |
| README/欢迎页/About「不上传」措辞统一 | payload README、setup.nsi 欢迎页删除绝对化「不上传任何用户数据」，统一为「持仓、AI Key、研判报告与界面偏好都只保存在本机；只有你主动点击…才会把对应内容发送到你配置的接口」；About 页原文已符合 | 代码 diff |

### 显示验证矩阵

| 条件 | 结果 |
| --- | --- |
| 1280 外框（内容约 1280×819）+ 深色 + 舒展 + 100% 缩放 | 截图 `g1`/`g2`/`g3`/`g4`/`g5`/`g6` |
| 980 外框（窄窗回落） | 截图 `g7`（侧栏收窄为图标、摘要两列换行） |
| 1920 外框（内容 1889×1013） | 截图 `g8b` |
| 浅色 + 紧凑 | 截图 `g9`（设置页）、`g10`（总览 1920） |
| 记录方式 | 窗口外框尺寸来自 SetWindowPos 实设值与 CUA window bounds；截图含标题栏；DPI=100%。innerWidth/innerHeight 为 WebView2 内部值，本轮未接 devtools，记录为外框−边框的近似值（≈外框宽−2 / 外框高−32） |
| 125% / 150% 显示缩放 | **NOT_RUN**（本轮未在改变系统 DPI 缩放的环境下截图） |

---

## 六、测试与交付

### 全量测试（从 `ed2975b` 工作区跑 `scripts/test.ps1`，本地完整测试，未推送）

```
==> 版本一致性检查（installer/check_versions.ps1）        通过
==> cargo clippy --offline --all-targets -- -D warnings   通过
==> cargo test --offline                                  test result: ok. 163 passed; 0 failed; 1 ignored
==> node --check（4 个前端文件）                          通过
==> node --test holdings-model.test.js                    30 pass / 0 fail
==> node --test research-model.test.js                    11 pass / 0 fail
==> node --test view-guard.test.js                        7 pass / 0 fail
TEST_OK
```

（CI：本轮未推送，CI 未触发；本地等效全量已跑。）

### 构建产物（隔离 dist：`%TEMP%\shisui-dist-1216`，未写正式更新目录）

| 项 | 值 |
| --- | --- |
| RELEASE_OK | 是（build_release.ps1 全链成功） |
| build_source_commit | `ed2975b6e2719b0fff3a8b5cfbf4ebfc549027b8` |
| Shisui-Setup-1.2.16.exe SHA256 | `004d9b8ed5d34a425b04436ee76373d6659aa9242887adf96bee05e5bcd7493f` |
| SETUP_SIZE | 24,360,108 字节 |
| target/release/shisui.exe SHA256 | `3e1f0184bccad1ef45a11da237c91f8282b667b05c63336b548cda91c50d3e31`（= payload = NSIS 内嵌，7z 验证一致） |
| INSTALLER/PAYLOAD FileVersion | 1.2.16 |
| ECHARTS_VERSION | 5.6.0 |
| LICENSE_SHIPPED_CRATES | 551（copied=509，no_license_file=42 但 license 字段可追溯） |
| LICENSE_BUILD_ONLY | 28 |
| 发布 | **未发布**（publish_update.ps1 用临时测试密钥验证到公钥匹配检查即阻断；updates 目录为空；正式更新目录未写） |

---

## 七、反例修复前后对照（抽样）

| 反例 | 修复前行为 | 修复后行为 | 证据 |
| --- | --- | --- | --- |
| 份额 `1,000` + `买入成本价=3.900` | 1000/3.9 ≈ 256（把单价当总额） | 成本 = 3.9 | UNIT `buy_cost_price_is_unit_price` |
| 强刷失败 | 当日缓存先被删 → 回退到更旧日期，当日好数据丢失 | 当日好数据保留并如实标 stale | UNIT `forced_refresh_failure_keeps_today_snapshot_as_fallback` |
| T 缺净值看折溢价 | 显示 T−1 折溢价，冒充当日 | stale + NAV_LAGS_CLOSE + 「历史参考，不是当日折溢价」 | UNIT `premium_requires_same_day_close_and_nav`（改断言） |
| 跟踪偏离 10%−8% | 1.10/1.08−1 ≈ 1.85pp（相对比值混标） | 2.00pp（算术差） | UNIT `tracking_difference_is_arithmetic_difference_not_ratio` |
| 指数代码 000300 行情符号 | 走证券规则 → sz000300 → sina kline 非数组 | sh000300 | UNIT `kline_url_reflects_production_symbol_mapping` |
| 挂起保存后连续确认两项 | 旧整份快照回写 → 先确认项丢失 | 两项都在（读改写） | UNIT `sequential_field_writes_persist_both_fields` + UI `g6` + 磁盘 app_prefs.json |
| 缺 `<Arguments>` 的任务 XML | 迁移脚本抛错（属性不存在） | 补元素后赋值，迁移成功 | C2 自检 fixture2 |
| 发布清单窜改 | 旧脚本无清单校验 | 「安装包哈希与构建溯源清单不一致…拒绝发布」 | C3 实测输出 |
| `1.2.16.0.1` / `1.2.16-rc` | 旧 valid_version 接受全数字多段 | 拒绝 | UNIT `version_format_is_strict` + PS `Get-NormalizedVersion` 实测 |
| 研判页估值渲染 | 反例报告称渲染失败 | 正常渲染 PE/点位/股债差 | UI 截图 `g4` |

---

## 八、报告与证据路径

- 本报告：`docs/acceptance/shisui/attempt-05/report.md`
- 截图目录：`docs/acceptance/shisui/attempt-05/screenshots/`
  - `g1-overview-1280-dark.png` — 总览 1280（收高、市场证据）
  - `g2-holdings-1280-dark.png` — 持仓页（两只同指数聚合、逐指数估值缺口、AI 次级按钮）
  - `g3-etf-metrics-510300.png` — ETF 核验（同日折溢价、算术差偏离 + 口径文字、「收盘价」图例）
  - `g4-research-default-1280.png` — 研判默认页回归（A4）
  - `g5-ai-unconfigured-template.png` — AI 未配置模板解读入口（A3/B2）
  - `g6-discipline-b4-both-confirmed.png` — B4 连续确认两项都在 + A5 修正文字
  - `g7-holdings-980-narrow.png` — 980 窄窗
  - `g8b-overview-1920.png` — 1920 宽
  - `g9-settings-light-compact.png`、`g10-overview-light-compact-1920.png` — 浅色 + 紧凑
  - `g8-overview-1920.png` — 1920 早期帧（研判页，保留作过程记录）
- C2 自检 fixture 与迁移输出：`src-tauri/target/test-tmp/c2-fixtures/`（task-old-path/no-args/correct 及 *.migrated.xml；target/ 内不入库）
- 构建溯源清单副本：`%TEMP%\shisui-dist-1216\build-manifest-1.2.16.json`（隔离目录，内容已抄录本文第六节）

---

## 九、未运行 / 未解决（如实列出）

1. **INSTALL_REAL = NOT_RUN**：未在隔离环境执行真实 NSIS 安装/卸载（含空格路径安装、任务迁移真机回放、卸载归属标记真机验证）。C2/C3 的相关逻辑以自检模式 + 构建期校验 + 7z 解包验证覆盖；真机安装验证留待具备隔离环境时补做。
2. **显示缩放 125% / 150% = NOT_RUN**：本轮所有截图在系统 100% 缩放下完成；125/150% 未验证。
3. **innerWidth/innerHeight 精确值**：未接 WebView2 devtools 读取；记录为窗口外框尺寸与截图尺寸（含标题栏 31px）的近似换算。
4. **CI**：本轮未推送，CI 未触发；本地 `scripts/test.ps1` 全量通过（等效本地验证）。
5. **净空备注**：GUI 隔离环境曾置于 %TEMP%，执行沙盒拒绝该路径写盘（os error 5），已迁移至仓库 `target/gui-env/` 后一切正常；该现象为测试环境限制，非应用缺陷（且顺带验证了 B4 失败路径的 UI 呈现）。
6. **遗留下一步（不在本轮范围）**：事件类风险证据（回购/解禁/汇金）仍未接入（研究优先状态维持如实缺口）；attempt-04 报告中提及的 OCR 准确性合成回归已在本轮 B1 修复中覆盖（`content_date`/列语义测试），真实 OCR 样本仍以既有用例为准。

## 十、结论（实施者自评）

- 任务书 A1–A5、B1–B4、C1–C3、第四组的全部 P 级反例均已实现修复并附「原反例→修→同一反例」证据；
- 技术分→加减仓/仓位比例/交易指令的禁令未破坏（`no directional verdicts anywhere` 测试持续通过；新输出仅为状态/原因码/口径说明）；
- 纯清理独立提交（`53af223`）；未推送、未发布、未触碰生产密钥与真实数据；
- 因 INSTALL_REAL 与 125%/150% 缩放两项 NOT_RUN，状态为 **IMPLEMENTED_WITH_VALIDATION_GAPS**，请独立验收复核。
