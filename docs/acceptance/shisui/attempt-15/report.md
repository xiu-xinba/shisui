# 拾穗 v1.3.2 · attempt-15 本地候选

- 起点：d1715edf6164a5e0cc6e3ce8125ec1c38351f0bd
- 最终构建提交：0feffc5d3fe8993e2271a4ba269d7c089133d350
- 最终验收提交：本报告所在提交。
- 工作区：干净（报告/证据提交前）。
- 交付状态：**CHANGES_REQUIRED**。原因：个股三表自动来源未接入；日报/导出/证据包尚未全部消费同一次报价快照；真实安装与 AI 受控回包缺失。

## 一、最终候选

- 安装包：target/release dist 132-attempt-15/Shisui-Setup-1.3.2.exe
- 大小：**24,634,335** 字节
- FileVersion：**1.3.2**
- SHA256：**f719b3bf332d6bf1cb092b366a5c40929bf8a80d3d55cae3d3b8a9b830fe8173**
- 内嵌主程序 SHA256：**d35b7ed97dd88ad44a158dbbe534ff878e00ed28af93ff75ff04684324c21df2**
- 构建清单：build-manifest-1.3.2.json（commit=0feffc5，source_clean=true，archive_check=OK）
- 隔离正向发布：待发布 target/test-tmp/updates-132-positive

## 二、安装 P0 / P1

- 未登记默认目录分支不再仅凭 CangMou.exe 写入 LegacyDir；必须 Software\CangMou\InstallDir 或旧卸载键 InstallLocation 指向该目录。
- 旧品牌原位路径、跨目录分支共享注册路径校验；单凭同名文件不授权清理。
- pending 保留首次前代身份；可信 1.2.15/1.2.16 旧独有文件按对应清单允许存在；用户新增/修改文件保留。
- 阶段记录失败 exit 7、提交核验 exit 8；现代卸载两份收据要求保留。
- 自检：C2_CONFLICT_SELFTEST_OK、C2_MANIFEST_SELFTEST_OK、C2_RETIRE_SELFTEST_OK、SETUP_FLOW_SELFTEST_OK；NSIS 1.3.2 编译通过。
- **真实安装/卸载/任务 = NOT_RUN**。

## 三、报价快照

- ensureQuoteSnapshot 改为按 holdingsRev + refreshGen 的 key；每个 key 独立 Promise，A 晚到不会覆盖 B，也不清除 B 的进行中状态。
- computeSignals 与 getPortfolioReview 消费同一快照；刷新递增 refreshGen。
- 保留原子 single-flight 与 5/4 反向对照测试。
- **未完成**：日报、导出、证据包仍未全部消费该快照；A→B 删除标的、短价失败恢复、缓存写失败 5/4、100 份持仓、备源冻结均未回放。该 P1 未完全关闭。

## 四、AI 与研报

- get_ai_config 改为只返回 configured/base_url/model；前端不再取得 Key。
- save_ai_config 留空 Key 时保留后端旧 Key；ai_chat 参数为空时回退使用后端已存配置。
- 新研报命令继续由后端构造请求和验证引用；固定免责声明不含禁止表述。
- **未完成**：受控 AI 回包（非法 JSON、错快照、未知/混合引用、温度 99.9、单位/日期错配、超时/取消/晚到）NOT_RUN；旧 AI 解读仍接受前端传入的可选 Key 参数（为空时走后端）。

## 五、财报

- FinancialReport 增加 normalized 标志：首次解析按单位归一，保存后再导入不重复乘单位；测试覆盖 100 万元 → 1,000,000 元往返。
- 指标独立计算：缺营收仍可算负债率；现金利润匹配 150 万/100 万 = 1.50 倍；报告期/披露日真实日历校验。
- 未做浦发银行 2024 年报原件映射、−1.55%/+23.31%/92.13% 对照、−7.3724 倍基线反例、更正版本/母公司与合并冲突。**NOT_RUN**。

## 六、数据源扩充

- 新增腾讯不复权日线备源：/appstock/app/kline/kline?param=<symbol>,day,,,<n>；主源新浪失败/坏正文时走同一生产 K 线入口。
- 真实查询：2026-11-22 对 sh510300 请求成功，HTTP 200、code=0、5 行，最后一行 2026-11-20 收盘 4.018；原始响应 evidence/tencent-kline-510300-20261122.json。
- 解析单测 tencent_kline_fallback_parses_unadjusted_day 通过。
- **未完成**：个股三表自动来源未接入（Tushare 或其他），因此数据源交付项未满足；腾讯来源标签仍沿用新浪口径，未逐响应展示实际来源；备源失败/坏正文/权限拒绝/冲突/口径不兼容回放未完成。
- 覆盖前后对照：行情仅增加一个备源入口，尚无同评估日有效/过期/缺失数量对比。

## 七、验证汇总

| 项 | 结果 |
| --- | --- |
| scripts/test.ps1 | TEST_OK |
| 版本一致性 | 1.3.2 / 1.3.2.0 通过 |
| Clippy | 通过（-D warnings，短 CARGO_TARGET_DIR） |
| Rust | **195 passed, 0 failed, 1 ignored** |
| Node | **58 passed, 0 failed** |
| 安装器自检 | 全部通过 |
| 归档 | ARCHIVE_CHECK=OK；601 许可证 |
| 真实 API | 腾讯 K 线 510300 HTTP 200/code=0（仅行情备源） |

## 八、NOT_RUN / 未关闭

1. 个股三表自动来源：NOT_RUN；数据源交付项未完成。
2. 同屏报价完整闭环（日报/导出/证据包、A→B、失败恢复、备源冻结）：未完成，P1。
3. AI 受控回包与旧 Key 参数收口：部分完成，受控回归 NOT_RUN。
4. 浦发年报对照、更正版本、母公司/合并冲突、负基数：NOT_RUN。
5. 1.3.2 真实安装、1.2.30→1.3.2 覆盖、完整旧版中断恢复、真实卸载、任务 XML、完整 App 内更新：NOT_RUN。
6. 系统 DPI、窄/宽窗完整矩阵、真实模型请求：NOT_RUN。

## 九、结论

未登记旧目录误删路径已关闭，报价快照代次、AI Key 后端读取、腾讯行情备源和财报归一往返有实质修复并通过工程回归；但个股三表来源、完整同屏报价和实机/AI 证据仍缺，状态为 **CHANGES_REQUIRED**，本机升级门槛 **PENDING**。
