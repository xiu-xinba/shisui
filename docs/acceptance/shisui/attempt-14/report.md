# 拾穗 v1.3.1 · attempt-14 本地候选

- 起点：bb3f6efacb87b92c2062f291ceb8fd92673be570
- 最终构建提交：5cb9cdfb2337eb22eae99d2d9f1a74c1d72a9632
- 最终验收提交：本报告所在提交。
- 工作区：干净（报告/证据提交前）。
- 交付状态：**CHANGES_REQUIRED**。原因：新增数据源未接入、AI Key 仍由旧通道前端传入、同屏报价快照只覆盖信号/组合审阅而未覆盖日报/导出，且缺少实机与真实取数证据。

## 一、最终候选

- 安装包：target/release dist 131-attempt-14/Shisui-Setup-1.3.1.exe
- 大小：**24,643,175** 字节
- FileVersion：**1.3.1**
- SHA256：**d0d1248311b7cf462a12b0c03ded2562bd60c36a6c135cb591467a21a027e563**
- 内嵌主程序 SHA256：**5f426bae0a22e3a973492cba3c7413d795b33dfd4045bd2fb9a4c26ca62f69c0**
- 构建清单：build-manifest-1.3.1.json（commit=5cb9cdf，source_clean=true，archive_check=OK）
- 隔离正向发布：target/test-tmp/updates-131-positive（latest 1.3.1、签名 128 十六进制字符）

## 二、证据投影修复

- PeAssess 使用 index_code，工作台改为读取 index_code；三个指数分别生成 pe:000300、pe:000905、pe:000016，并新增 pe:<code>:value。
- 结构差 0.03 改为 3.00，单位 percentage_point，不再显示 0.03%。
- tech:null 不再生成 neutral/available；技术观察缺失进入缺口。
- 新增 SourceStatus 投影：来源 key、数据日期、缓存抓取日、stale、原因进入 source:<key> 证据。
- PE 证据带 sample 和 window_start/window_end；股息/盈利价差带 history_len 与较早参考。
- 测试：snapshot_is_deterministic_and_has_ids、research projection 相关测试；生产 JSON 结构夹具。
- **未完成**：桌面、日报、AI 请求、证据包四入口同值一致性测试；真实 MarketReview/SignalView/SourceStatus 生产序列化夹具仅覆盖部分字段。

## 三、同次刷新报价

- 新增 get_quote_snapshot 命令：一次取逐代码报价，返回 id、created_at、quotes。
- compute_signals 接受可选 quotes；get_portfolio_review 接受可选 quotes；前端 ensureQuoteSnapshot 在持仓版本内只构建一次，并传给信号与组合审阅。
- 保留原子 single-flight 与 quote_single_flight_atomic_find_or_insert_race（抓取次数 1，两端 5 元）。
- **未完成**：日报、导出、证据包仍可能单独取价；首次短价失败后审阅恢复、缓存写失败后 5/4、100 份持仓同屏金额、备源选定后冻结均未回放。该 P1 仍未关闭。

## 四、工作台代次与财报

- 构建、生成、财报解析、导入均带 w.seq；范围切换递增 seq，旧成功/失败不覆盖新范围。
- 财报指标独立计算：缺营收仍可计算负债率；现金利润匹配为倍数（150 万/100 万 = 1.50 倍），不再显示百分比。
- 报告期/披露日使用真实日历；披露日早于期末拒绝；市场限制 SH/SZ/BJ；单位仅元/万元/亿元。
- 万元往返：解析后字段归一为元；再次导入同一 JSON 会再次乘单位，当前未保存原始单位/原始值，**往返仍可能重复换算**，未关闭。
- UI_REAL：1.3.1 隔离启动，工作台构建快照 27 条可用/1 缺口；结构差显示 3.00 percentage_point；截图 evidence/ui-real-workbench-1.3.1-1280x820-dark.png。
- 未做：浦发银行 2024 年报人工映射、−1.55%/+23.31%/92.13% 对照、−7.3724 倍基线反例、更正版本、合并/母公司冲突、真实公告 PDF。

## 五、数据源扩充

- 本轮**未接入** Tushare 或其他新增行情/财报来源；未读取 Token，未做真实查询。
- 现有来源仍是新浪、东财、中证、中债、乐高/乐咕、基金档案。
- 覆盖缺口：指数/ETF 备源、交易日历、基金净值备源、个股三张报表自动来源均未新增。
- 权限/许可核对、主备源选择、备源冻结、HTTP 200 坏正文、凭据缺失、旧缓存、两源冲突、口径不兼容回放均 **NOT_RUN**。
- 因此“新增数据源实际补齐字段”的验收为 **NOT_RUN**，不声称覆盖提升。

## 六、安装恢复

- 保留现代原位 CangMou.exe 保护、可信 1.2.15/1.2.16、.NET SHA-256 与 UTF-8 BOM。
- pending 保留首次前代身份；pending 前代哈希匹配可信 1.2.15/1.2.16 时，旧独有文件按旧清单允许存在，不删除、不覆盖。
- 旧品牌目录必须有 Software\CangMou\InstallDir 或旧卸载键 InstallLocation 指向；单凭同名 CangMou.exe 不认定。
- 阶段记录失败 exit 7、提交核验 exit 8；现代卸载两份收据要求保留。
- 自检：C2_CONFLICT_SELFTEST_OK、C2_MANIFEST_SELFTEST_OK、C2_RETIRE_SELFTEST_OK、SETUP_FLOW_SELFTEST_OK、NSIS 1.3.1 编译通过。
- **真实安装/卸载/任务 = NOT_RUN**：无 Sandbox/VM，未授权宿主机安装。

## 七、验证汇总

| 项 | 结果 |
| --- | --- |
| scripts/test.ps1 | TEST_OK |
| 版本一致性 | 1.3.1 / 1.3.1.0 通过 |
| Clippy | 通过（-D warnings） |
| Rust | **194 passed, 0 failed, 1 ignored** |
| Node | **58 passed, 0 failed** |
| 安装器自检 | 全部通过 |
| 归档 | ARCHIVE_CHECK=OK；601 许可证 |
| 发布负例 | 1.3.1 包目标为目录拒绝；旧 1.2.31 latest/包不变 |

## 八、NOT_RUN / 未关闭

1. 新增数据源接入与真实覆盖：NOT_RUN。
2. 同屏报价快照完整闭环（日报/导出/备源/失败恢复）：未完成，P1。
3. AI Key 后端收口、旧 AI 通道重构：未完成，P1。
4. 财报原始单位/值往返、浦发年报对照、更正版本、合并/母公司冲突：NOT_RUN。
5. 受控 AI 回包、超时/取消/过期、未知引用：NOT_RUN。
6. 1.3.1 真实安装、1.2.30→1.3.1 覆盖、完整旧版中断恢复、真实卸载、任务 XML、完整 App 内更新：NOT_RUN。
7. 真实财报公告、策略回测、系统 DPI、窄/宽窗完整矩阵：NOT_RUN。

## 九、结论

证据投影、工作台代次、报价快照前端传递、财报指标独立计算和安装 pending 守卫有实质修复并通过工程回归；但新增数据源、完整报价快照、AI Key 收口、财报往返与实机验证仍缺，状态为 **CHANGES_REQUIRED**，本机升级门槛 **PENDING**。
