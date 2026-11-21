# 拾穗 v1.3.0 · attempt-13 本地候选

- 起点：fece00bfc228f4cc6c4e25b52711519d9e30c9c7
- 最终构建提交：bf6c83b6d6eb599aeda9e9d7f93136717d19f186
- 最终验收提交：本报告所在提交。
- 工作区：干净（报告/证据提交前）。
- 交付状态：**CHANGES_REQUIRED**。原因：attempt-12 的“同一次桌面刷新共用逐代码报价快照”P1 仍未完整落地。

## 一、最终候选

- 安装包：target/release dist 130-attempt-13/Shisui-Setup-1.3.0.exe
- 大小：**24,611,630** 字节
- FileVersion：**1.3.0**
- SHA256：**055e75c38075a9baa68ff78144cbcb9637b7ff34faf3ccc9c46200c488e68c39**
- 内嵌主程序 SHA256：**08f3cf8893e0ac729ba9f35fa585fd97c5ebdda25951e11297e5f42ecfeef0ba**
- 构建清单：build-manifest-1.3.0.json（commit=bf6c83b，source_clean=true，archive_check=OK）
- 隔离正向发布：target/test-tmp/updates-130-positive（latest 1.3.0、签名 128 十六进制字符）

## 二、安装恢复与归属

- 现代原位升级不再因 PreviousShisuiDir==INSTDIR 授予 LegacyOwned=1；只有实际旧品牌目录才进入旧品牌清理。
- 冲突助手增加现代收据防御：现代目录即使被错误传 LegacyOwned=1 也不放行清单外 CangMou.exe。
- pending 保留首次 previous_dir/previous_exe_sha256/previous_version；重试/后续阶段不再用新主程序覆盖。
- pending 前代哈希匹配可信 1.2.15/1.2.16 时，允许两份旧清单中的旧独有文件继续存在（不删除、不覆盖）；用户新增路径仍冲突。
- 旧品牌目录必须有 Software\CangMou\InstallDir 或旧卸载键 InstallLocation 指向该目录，不能仅凭同名 CangMou.exe 认定。
- 阶段记录失败 exit 7、提交核验失败 exit 8；载荷 5、新卸载入口 3、退役 2、任务 4、撤销失败 6。
- 提交前回读 DisplayVersion，检查桌面/开始菜单快捷方式和 .shisui-owned。
- 现代卸载：只有 .shisui-dirs、只有文件清单、标记存在但两份收据缺失均停止；uninstall_manifest.ps1 的 DirsManifest 必填。

**证据**：conflict_selftest.ps1 输出 C2_CONFLICT_SELFTEST_OK（现代收据 + CangMou.exe + LegacyOwned=1 返回 2、哈希不变；pending 旧独有文件允许；用户新增文件拒绝）；uninstall_manifest_selftest.ps1 输出 C2_MANIFEST_SELFTEST_OK；setup_flow_selftest.ps1 输出 SETUP_FLOW_SELFTEST_OK；NSIS 1.3.0 编译通过。**真实安装/卸载/任务 = NOT_RUN**。

## 三、市场证据与研报

- core/research.rs：EvidenceSnapshot（id、结构版本、规则版本、评估日、覆盖统计、逐条证据 id/值/单位/日期/来源/状态/原因/窗口/样本/缺口）。
- 范围 market/portfolio/stock；市场无持仓也可构建；组合使用冻结信号与共享报价；个股使用选定财报。
- core/research_cmd.rs：构建快照、生成研报、保存、列表、加载、导出 JSON/Markdown、导出证据包、导入校验、财报解析/保存/列表。
- AI 研报：后端从冻结快照构造请求；允许引用 id 白名单；解析结构化 JSON；未知引用、超长、禁止表述由本地验证器降级/标记；AI 未配置/失败返回 deterministic 或 ai_degraded。
- 研报保存 reports/research/<snapshot>-<time>.json/.md；导出 exports/*；导入限制 4MB，校验快照与引用。
- UI_REAL：1.3.0 隔离启动，研报工作台可见；构建市场快照得到 10 条证据/1 个缺口；生成 deterministic 研报 6 条发现并保存；个股模式解析示例财报（万元→元、同比/负债率）并生成 19 条证据研报；导出 JSON/MD 与证据包成功。
- 截图：evidence/ui-real-research-workbench-1280x820-dark.png、evidence/ui-real-stock-report-1280x820-dark.png。

**缺口**：未用受控 AI 回包验证合法/非法 JSON、未知引用、超时、取消、过期响应；未验证桌面、日报、AI 请求、导出四者对同一快照的一致性；未做公开 A 股公告原件对照；示例财报为合成数据；旧 AI 设置/解读通道仍由前端传 Key（新研报命令使用后端配置）。

## 四、P1 · 同次刷新报价快照

- 保留原子 single-flight 与既有测试。
- 新增 quote_single_flight_atomic_find_or_insert_race：两个线程同时进入，抓取次数 1，两端均 5 元。
- **未完成**：总览、列表、排序、详情、组合审阅仍分别调用现有命令，没有统一的带代次逐代码快照；信号失败后组合审阅单独成功仍可能形成同屏缺价/有价。该 P1 仍可复现，故状态为 **CHANGES_REQUIRED**。

## 五、个股财报

- 字段：营收、归母净利润、经营现金流、总资产、总负债、权益；可选上期营收/净利、资本支出。
- 校验：6 位代码、报告期、CNY、元/万元/亿元、合并/母公司；真零保留；负/零基数同比不适用并给原因；现金利润匹配分子分母同范围。
- 计算：同比、负债率、现金利润匹配、自由现金流代理（经营现金流 − 资本支出，明确为代理）。
- 测试：financial_json_converts_unit_and_metrics；UI 实测解析示例公司 2025-12-31。
- **真实公告 PDF/披露对照、更正版本、币种冲突、累计/单季推导 = NOT_RUN**。

## 六、验证汇总

| 项 | 结果 |
| --- | --- |
| scripts/test.ps1 | TEST_OK |
| 版本一致性 | 1.3.0 / 1.3.0.0 通过 |
| Clippy | 通过（-D warnings） |
| Rust | **193 passed, 0 failed, 1 ignored** |
| Node | **58 passed, 0 failed** |
| 安装器自检 | C2_SELFTEST_OK、C2_MANIFEST_SELFTEST_OK、C2_CONFLICT_SELFTEST_OK、C2_RETIRE_SELFTEST_OK、SETUP_FLOW_SELFTEST_OK、RELEASE_CHAIN_SELFTEST_OK、PATH_GUARD_OK |
| 归档 | ARCHIVE_CHECK=OK；NO_TRAILING_NEWLINE；601 许可证；ECharts 5.5.1 / zrender 5.6.0 |
| 发布负例 | 1.3.0 包目标为目录被拒绝；旧 1.2.31 latest/包 SHA 不变、签名 128 字符 |

## 七、NOT_RUN / 未关闭

1. P1 同屏报价快照：未完成，状态 CHANGES_REQUIRED。
2. 真实安装：1.3.0 干净新装、1.2.30→1.3.0 覆盖、完整 1.2.15/1.2.16 中断恢复、真实卸载、任务 XML、含空格跨目录 = NOT_RUN。
3. 完整 App 内更新链：1.3.0 未发布到正式更新目录；未从 1.2.30 跑 check_update → install_update。
4. AI 受控回包/隐私边界：NOT_RUN；旧 AI 通道 Key 仍由前端传入。
5. 真实财报公告对照、策略回测/point-in-time、系统 DPI、窄/宽窗完整矩阵 = NOT_RUN。

## 八、结论

市场证据快照、研报工作台、个股财报首版、安装 pending/旧品牌守卫已实现并通过工程回归；但同屏报价 P1 未关闭，AI 受控验证和实机安装缺失，交付状态为 **CHANGES_REQUIRED**，本机升级门槛 **PENDING**。
