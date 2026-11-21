# 拾穗 v1.2.28 整改与独立复验交付 · attempt-09

- 验收基线：`4f07dc86beb47e3508b2c900fc054aaedfebef55`（1.2.25，构建 `96cebfc`）
- 本轮起点 HEAD：`4f07dc86beb47e3508b2c900fc054aaedfebef55`；工作区干净；旧 attempt-07/08 报告、旧包、旧正负例目录保留。
- 最终构建提交：`912cd18e3b47e7f01aad33f559c23205b736ef4f`（1.2.28）
- 最终验收提交：本报告所在提交。
- 边界：未推送、未正式发布、未创建远程标签、未读取生产私钥、未写正式更新目录；真实安装/升级/卸载/任务写入未在本机执行。

## 一、提交与版本

| 提交 | 版本 | 内容 |
| --- | --- | --- |
| `56b1468` | 1.2.26 | 逐路径安装冲突助手、现代卸载清单守卫、退役/任务迁移提交顺序、File.Replace null/目录守卫 |
| `0d6954d` | 1.2.27 | 国债展示复用评估域、日报只消费共享报价、无效日历日期 |
| `7c7e743` | 1.2.28 | 持仓加载门、动态重选冻结、选择器代次、B4 提示、B1 日期、OCR 预览不重载 |
| `e52ba53` | 1.2.28 | 退役自检绑定 1.2.16 包 `004d9b`、失败状态保留与顺序断言 |
| `912cd18` | 1.2.28 | 退役先于任务迁移；任务失败用 `-Undo` 恢复旧卸载入口（最终构建） |
| `e1c1e82` | 1.2.28 | PowerShell 5.1 BOM 保持（发布脚本） |

版本同步：`Cargo.toml`、`Cargo.lock` 的 `shisui` 条目、`tauri.conf.json`、`setup.nsi` fallback/4-part 均为 1.2.28 / 1.2.28.0；`check_versions.ps1` 通过。

## 二、修复矩阵

### C2.1 · P0 取消整目录归属放行

- **原反例**：注册路径或“标记 + 清单”命中后 `Goto conflict_done`，整个目录跳过预检；随后无条件删除 `CangMou.exe`。有效拾穗目录后来放入 `CangMou.exe` 会被误删。
- **修复**：`setup.nsi:263-330` 不再整目录放行，改为调用 `installer/check_install_conflict.ps1`；助手按清单逐文件核对，清单外文件（含 `CangMou.exe`）报冲突；只有标记+两份清单+清单内路径才允许覆盖。`CangMou.exe` 不再无条件删除。
- **正常对照**：有效现代安装清单内文件允许原位升级；真旧版 `LegacyOwned=1` 允许已知旧文件；普通空目录允许。
- **实测**：`conflict_selftest.ps1` 输出 `C2_CONFLICT_SELFTEST_OK`，覆盖普通用户文件、陈旧注册路径+外来文件、现代目录+外来 `CangMou.exe`、单一标记、损坏清单、真旧版原位；冲突前后文件 SHA256 不变。`uninstall_manifest_selftest.ps1` 的无效断言已改为带路径反斜杠，输出 `C2_MANIFEST_SELFTEST_OK`。
- **证据级别**：STATIC + UNIT（生产助手/生产接线静态断言）。**INSTALL_REAL = NOT_RUN**：无 Windows Sandbox/VM，未在真实安装器上比较文件名/SHA256/共享注册状态的零部分变更。

### C2.2 · P0 退役纳入跨目录升级的提交条件

- **原反例**：新快捷方式、注册项、任务迁移先写，最后才退役；助手 exit 2 时静默分支只记日志，安装器仍成功。
- **修复**：`setup.nsi:348-410` 在写快捷方式/注册项之前完成 `WriteUninstaller`、退役、任务迁移；`WriteUninstaller` 失败 exit 3，退役失败 exit 2，任务迁移失败 exit 4，均 `Quit`；退役失败时任务尚未迁移，旧注册/快捷方式/任务保持原状；任务迁移失败时调用退役助手 `-Undo` 把旧卸载入口恢复，再 exit 4。同目录 exit 11、旧入口不存在 exit 13 视为无需退役。
- **实测**：`retire_old_selftest.ps1` 使用真实 attempt-05 原包 `C:\Users\31948\AppData\Local\Temp\shisui-dist-1216\Shisui-Setup-1.2.16.exe`（构建 `ed2975b6e2719b0fff3a8b5cfbf4ebfc549027b8`，SHA256 `004d9b8ed5d34a425b04436ee76373d6659aa9242887adf96bee05e5bcd7493f`），输出 `C2_RETIRE_SELFTEST_OK`；覆盖成功退役、空前代 exit10、同目录 exit11、目标名被占用 exit2 且旧入口/旧状态哈希不变；静态断言退役发生在写快捷方式和注册项之前。此前 `949c0735…` 包边车声称 `cda933a`、归档含该源码未打包清单的差异继续保留，不作为旧卸载行为已核对原包。
- **证据级别**：STATIC + UNIT（生产助手/顺序接线）。**INSTALL_REAL = NOT_RUN**：真实跨目录/原位/静默升级、新卸载入口写入失败、任务迁移失败注入均需隔离 VM。

### C2 · P2 清单版卸载遇到坏元数据应拒绝

- **原反例**：现代安装清单缺失时走旧版删除分支，会删除用户同名 `使用说明.txt`/`task_setup.log`；`.shisui-dirs` 缺失/是目录时助手可能继续。
- **修复**：`uninstall_manifest.ps1:42-79` 两阶段校验，`DirsManifest` 非空但缺失/不是普通文件时直接拒绝；`setup.nsi:548-570` 现代标记存在但清单缺失时 `Abort`，不再进入旧版分支；旧版分支也不再删除 `使用说明.txt`/`task_setup.log`。
- **实测**：`C2_MANIFEST_SELFTEST_OK` 覆盖首项有效、后续文件项为目录零删除；文件清单合法、目录清单后部越界零删除；`.shisui-dirs` 实际为目录时首项 `Shisui.exe` 保留；无末尾换行/CRLF/LF/空行/空目录/外来非空目录/路径含空格回归。
- **证据级别**：UNIT（生产助手）。**真实卸载 = NOT_RUN**。

### C3 · P1 已有 latest.json 时正常发布

- **原反例**：Windows PowerShell 5.1 将 `File.Replace` 第三参数字面 `$null` 绑定为空路径，已有清单再发布报 “The path is not of a legal form”。
- **修复**：`publish_update.ps1:220` 改传 `[NullString]::Value`；新增 `latest.json` 实际为目录时拒绝替换；保留同版本不同哈希拒绝、同包幂等、互斥路径规范化和原子替换。
- **实测（Windows PowerShell 5.1）**：
  - 先复制 1.2.25 正向目录，再发布最终 1.2.28：`SUCCESSOR_EXIT=0`，latest 从 `efd90205…` 变为 `0d371284…`（`updates-1228-successor`）。
  - 同包重发：`REPUBLISH_EXIT=0`，进入已有清单替换分支，签名 128 位。
  - `-FailStage latest-switch`：exit 1，旧 latest 哈希不变。
  - 真实锁定 latest 后替换：exit 1，旧 latest 可读、签名 128 位、包 SHA256 匹配。
  - `latest.json` 实际为目录：exit 1，仍为目录。
  - 同版本不同哈希：拒绝覆盖，原有包不变。
- **正向目录**：`target/test-tmp/updates-1228-final`，单独保留；独立读回 `Shisui-Setup-1.2.28.exe` 24,450,337 字节、SHA256 `0d371284…`、签名 128 位、构建提交 `912cd18`。
- **证据级别**：INTEGRATION（真实发布脚本/隔离目录）。正式更新目录 = NOT_RUN。

### B3.2 · P1 统一报价覆盖、现价、盈亏和缺失口径

- **原反例**：日报汇总和明细仍从技术序列兜底取价；桌面 1 根 K 线、日报 250 根缓存键不同。
- **修复**：`data.rs:holding_quotes` 为桌面/日报唯一 1 日报价入口；`report.rs:127-142` 用共享报价覆盖 `price`，`report.rs:483-520` 明细只读 `r.price`，删除两处技术序列兜底；`quote_date/quote_source` 在日报“报价来源”实际展示。
- **实测**：`report_table_uses_shared_quote_and_never_tech_fallback`：510300/100 份/成本 3 元、共享价 5 元 → 明细 `5.000 | 3.000 | 100 | +66.7%`，报价日期 2026-11-18 出现；移除共享报价但保留健康技术序列 → 现价/浮盈为 `—`，不出现 `+33.3%`。`shared_quote_drives_market_value_500`：桌面组合入口同一报价 → 500 元、无未报价。30 条技术行情 + 共享报价的旧测试继续通过。
- **证据级别**：UNIT（生产日报渲染/组合入口）+ STATIC。**双缓存 5/4 元离线双入口回放 = NOT_RUN**；共享函数存在不等于桌面/日报两个生产入口的缓存夹具已闭环。

### A5 · P2 国债原始展示复用估值有效性

- **原反例**：原始展示只取最后一条，未来/51% 越界/同日冲突可能成为当期；无效日期可能被规范化成正常日期。
- **修复**：`data.rs:bond_display` 使用评估日、`YIELD_MAX`、同日去重和最新候选规则；最新候选 51%/null/冲突返回 None，不回退较早值；`normalize_date` 用 `NaiveDate` 校验日历日期，`2026-02-31`/`99999999` 返回空；`valuation.rs` 保留 `SPREAD_DATE_CONFLICT` 与历史参考。
- **实测**：`bond_display_rejects_future_out_of_range_duplicate_and_conflict` 覆盖 51%、未来日期、重复 2.50、同日 2.50/3.50、最新 null；`bond_latest_null_keeps_candidate_and_history_reference` 仍为当期不可用、历史 +0.50@2026-11-20；冲突两种行序一致；PE=0/零股息/分红守卫回归通过。
- **证据级别**：UNIT。研判页面/日报真实供应商回放 = NOT_RUN。

### B2 · P2 日期有效性与来源可用性独立

- **修复**：结构分化两条日线、长期估值失败分别 push 来源；空日期标 `NO_VALID_DATE`；无效日历日期归一为空，不再标正常有效日期。
- **实测**：`normalize_date_handles_common_formats` 增加 `2026-02-31`/`99999999` → 空；来源分项代码路径静态核对。**真实一侧失败/回退注入 = NOT_RUN**。

### P1 · 持仓成功加载是变更前提

- **原反例**：首次读取失败后内存 `rows=[]`，用户添加/导入可保存空快照覆盖磁盘。
- **修复**：`holdings-model.js:151-174` `createCommitQueue` 增加 `canSave`，保存前拒绝；`app.js:52/600` 维护 `holdingsLoadState=loading|ready|error`，加载失败显示错误/重试，加载中禁止添加/导入/保存。
- **实测（UI_REAL，最终构建）**：隔离 APPDATA 中将 `holdings.json` 替换为目录，真实 `load_holdings` 拒绝；页面状态 `error`、rows=0；调用生产 `commitHoldings` 返回“持仓尚未成功读取，已拒绝提交”，磁盘未被覆盖；恢复文件后重试 → `ready`、5 行。Node 测试 `P1 持仓未成功读取时拒绝保存` 断言 `save_holdings` 调用 0 次。
- **证据级别**：UI_REAL + UNIT。首次读取挂起时尝试添加的完整 UI 点击未单独注入，**UI_MOCK/NOT_RUN**。

### A2 · P1 动态重选入口受保存冻结

- **修复**：`showPreviewFailure` 的重选按钮在 `importCommitPending` 时 disabled 且事件守卫；`pickAndRecognize`/`pickAndParseHoldingsFile` 首个 IPC 前检查提交状态。
- **实测**：代码/静态；保存挂起 + 预览 IPC 失败的组合未在 UI 中强制注入，**UI_MOCK/NOT_RUN**；普通预览失败反馈、未核对不保存已由 UI_REAL 覆盖。

### A2 · P2 所有选择器返回分支校验代次

- **修复**：图片选择器成功/取消/异常/清理均校验 `pickSeq`；文件选择器取消/异常/成功校验 `runId`；旧代次不修改忙碌、按钮、提示、错误和路径。
- **实测**：静态/代码路径；原生对话框旧返回、旧取消、旧拒绝未自动化，**UI_MOCK/NOT_RUN**。上一轮旧 AI 重试、详情 rAF 旧帧不顶替导入的 UI_REAL 证据保留（1.2.25 构建，相关代码本轮未改）。

### B4 / B1 · 偏好与日期补充

- **修复**：`disciplineLastError` 旧成功仍重读持久化状态但不清除较新失败提示；`content_date` 只解析紧邻标签的前 8/10 字符，`99999999` 不再借后续买入日期；OCR 核对勾选使用 `keepPreview`，不重复 IPC 读图。
- **实测**：Rust 日期测试通过；OCR UI_REAL：勾选一行后图片仍在、计数从“2 行待核对”变为“1 行待核对”，第一次合并仍阻止；两行未核对提示正确。B4 A/B 晚到成功/失败的 UI 注入 **NOT_RUN**；共享模型旧测试继续通过。
- **证据级别**：UNIT + UI_REAL（OCR）。B4 = STATIC/UNIT，UI 未注入。

### UX · 首屏与键盘路径

- **实测（UI_REAL，最终构建，1280×820，DPR 1）**：五行 bottom=538/594/650/706/763，底栏 top=792；`ui-real-01`。
- OCR：预览 `complete=true`、`naturalWidth=900`、data URL；2 行核对框；勾选一行后剩余 1 行；`ui-real-03/04`。
- 加载失败：真实后端读取拒绝页面、重试恢复；`ui-real-02`。
- 125%/150% 仍引用 attempt-07 的 WebView2 强制设备缩放证据，**不是系统 DPI**；本轮未重跑。

## 三、统一验证

| 项 | 结果 |
| --- | --- |
| `scripts/test.ps1` | TEST_OK |
| 版本一致性 | 1.2.28 / 1.2.28.0 通过 |
| Clippy | 通过（`-D warnings`） |
| Rust | **187 passed, 0 failed, 1 ignored** |
| Node | **57 passed, 0 failed**（holdings 36 / research 13 / view-guard 8） |
| 安装器自检 | C2_SELFTEST_OK、C2_MANIFEST_SELFTEST_OK、C2_CONFLICT_SELFTEST_OK、C2_RETIRE_SELFTEST_OK、RELEASE_CHAIN_SELFTEST_OK、PATH_GUARD_OK |
| 归档 | ARCHIVE_CHECK=OK；末项 THIRD_PARTY_NOTICES.md|licenses；NO_TRAILING_NEWLINE；601 许可证 |
| 依赖资产 | ECharts 5.5.1 / zrender 5.6.0；d3、plist LICENCE、zopfli COPYING 正文可查 |
| 发布 | 后继版本、同包重发、同版本异哈希、latest-switch、真实锁定替换、latest 为目录均已实测 |
| 构建入口回滚 | 上一轮 `-RestoreFail setup` exit=1、备份保留；本轮回归保留 |

## 四、最终产物

- 安装包：`target/release dist 1228-final2/Shisui-Setup-1.2.28.exe`
- 大小：**24,450,337** 字节
- FileVersion：**1.2.28**
- SHA256：**0d37128412e8748ca8ed07ac295f2ca4e7e7d71064b3fecf34d471ec518cc3d5**
- 内嵌主程序 SHA256：**739e2c25814efadf3e3c89312a656f90241635cfdcdf7d3b1b12de884a6b0e2f**
- 构建清单：`build-manifest-1.2.28.json`（commit=`912cd18`，source_clean=true，archive_check=OK）
- 隔离正向发布目录：`target/test-tmp/updates-1228-final`（latest 1.2.28、包 24,450,337 字节、SHA256 一致、签名 128 位）
- 负例目录：`updates-1228-neg`、`updates-1228-hashneg`、`updates-1228-latestdir` 等单独保留。

## 五、NOT_RUN / 未关闭

1. **INSTALL_REAL**：真实 1.2.16→1.2.28 跨目录/原位/静默升级、冲突目录拒绝、新卸载入口写入失败、退役失败后旧安装可用、任务迁移失败注入、真实卸载——本机无 Windows Sandbox/VM，全部 NOT_RUN。C2.1/C2.2 目前是生产助手 + 生产接线静态/单元证据，不能替代安装矩阵。
2. **B3.2 双缓存 5/4 元**：桌面/日报两个生产入口的共享缓存夹具回放未执行；只有共享函数、组合入口 500 元、日报 5 元/+66.7% 的单入口/渲染测试。
3. **B2 真实一侧失败/回退**：无真实供应商 HTTP 注入；只有日期校验和来源代码路径。
4. **A2 原生选择器竞态/保存冻结动态重选**：无对话框自动化与长保存注入，NOT_RUN。
5. **B4 A/B 晚到成功/失败**：未用生产按钮注入，NOT_RUN。
6. **系统 125%/150% DPI**：只有 WebView2 强制设备缩放证据。
7. **真实 AI、生产签名、正式更新目录**：按边界未执行。

## 六、结论

代码层面已关闭本轮四个优先项：逐路径安装冲突、退役纳入提交条件、现代卸载坏清单拒绝、已有 latest 时正常发布、持仓加载失败禁止空快照保存；并补齐 B3.2 共享报价消费者、A5 国债展示、B1 日期与 A2 动态重选守卫。最终构建通过完整测试、归档、发布正反例和 UI_REAL。

因真实安装/升级/卸载矩阵、双缓存共享报价回放、真实供应商故障注入、原生选择器竞态和系统 DPI 仍为 **NOT_RUN**，本轮状态：

**IMPLEMENTED_WITH_VALIDATION_GAPS**

不声称 READY_FOR_INDEPENDENT_REVIEW；等待隔离 VM 补齐实机矩阵后复验。
