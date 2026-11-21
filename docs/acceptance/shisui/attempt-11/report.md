# 拾穗 v1.2.30 · attempt-11 安装整改与本地候选

- 基线：`3e398045a50f3a9a4899bd814617242cb59eec04`（1.2.29）
- 上轮构建：`7bbd0d9895e27f9c3e767d9b037ede6fd351ec72`
- 最终构建提交：`40f628cd15d25b471d0ae9409ecc2fff0b0b88f1`（1.2.30）
- 最终验收提交：本报告所在提交。
- 工作区：干净（报告/证据提交前）。
- 边界：未推送、未创建远程标签、未读取生产私钥；已按用户明确授权写入本机真实更新目录并完成一次静默安装。

## 一、最终候选

- 安装包：`target/release dist 1230-attempt-11-final4/Shisui-Setup-1.2.30.exe`
- 大小：**24,480,350** 字节
- FileVersion：**1.2.30**
- SHA256：**eb4d2dc6c2590718f7a498aede22253a57f7140133a901d5e1da03e10bb9117b**
- 内嵌主程序 SHA256：**95ffef1bdc434871ff9c0b134d9537cfaa861400f36e9da897ba392c0b63fd10**
- 构建清单：`build-manifest-1.2.30.json`（commit=`40f628c`，source_clean=true，archive_check=OK）
- 本机真实更新目录：`%APPDATA%\ashare-quant\updates`（latest 1.2.30、包 24,480,350 字节、SHA256 一致、Ed25519 签名 64 字节/128 十六进制字符）

## 二、P0 · 普通安装 exit 5 误报

**基线反例**：`setup.nsi` 在载荷前执行 `DeleteRegKey ... Uninstall\${LEGACY_DIR}`；键不存在时设置 NSIS 错误标志，后续 `IfErrors install_payload_failed` 将其误判为载荷失败，普通新装/无旧品牌注册项的升级/静默更新返回 exit 5，新卸载入口尚未写入。

**修复**：
- 将旧品牌清理（`CangMou.exe`、快捷方式、旧任务、旧注册项）移到新安装主程序、两份清单、新卸载入口、快捷方式/注册项提交成功之后。
- 载荷前 `ClearErrors`，载荷写入后检查错误并核验 `Shisui.exe`、`.shisui-files`、`.shisui-dirs` 实际落地；`WriteUninstaller` 后清错、检查错误并核验 `Uninstall.exe`；旧品牌清理后再次 `ClearErrors`，不再污染成功路径。
- 阶段失败码：载荷 exit 5、新卸载入口 exit 3、退役 exit 2、任务迁移 exit 4、撤销失败 exit 6；提示指出阶段。

**实测**：`setup_flow_selftest.ps1` 输出 `SETUP_FLOW_SELFTEST_OK`，静态断言旧品牌注册项清理在载荷/快捷方式之后、pending 在载荷前、载荷前有 `ClearErrors`、exit 3/5/6 分支存在；NSIS 编译通过。

**真实安装**：2026-11-21 在用户明确授权下，从 `E:\Shisui` 的 **1.2.15** 执行最终候选 `/S` 静默安装，安装器 **exit 0**；安装后 `E:\Shisui\Shisui.exe` FileVersion=**1.2.30**、SHA256=`95ffef1b…`，注册表 `DisplayVersion=1.2.30`，`.shisui-files/.shisui-dirs/.shisui-owned` 与 `Uninstall.exe` 均落地。该入口不是 App 内一键更新助手（见第七节），但已证明普通静默安装不再被旧注册项误报为 exit 5。**干净用户全新安装 = NOT_RUN**。

## 三、P1 · 归属、原址重试与撤销

### 逐路径归属和目标类型

- 助手现在读取 `.shisui-dirs` 内容，校验目录目标实际为目录、文件目标实际为文件；空目录占用 `README.txt`、文件占用 `assets` 目录均在修改前返回具体路径。
- `Uninstall.exe` 不再无条件放行：仅现代收据、可信 1.2.16、pending 或旧品牌场景允许；陈旧注册路径只有同名 `Uninstall.exe` 会被拒绝。
- 1.2.16 继续以实际 `Shisui.exe` 版本 1.2.16 + SHA256 `3e1f0184…` + 933 项归档清单识别；清单外 `CangMou.exe` 拒绝且哈希不变。旧品牌 `LegacyOwned` 不再对 `assets/licenses` 整目录放行。
- 现代安装缺一份/两份收据、收据损坏、路径非法、目标类型冲突均在修改前退出；现代卸载缺收据时停止，不落入旧版删除分支。

**实测**：`conflict_selftest.ps1` 输出 `C2_CONFLICT_SELFTEST_OK`，覆盖空目录占文件、文件占目录、陈旧注册同名 `Uninstall.exe`、可信 1.2.16、伪造 1.2.16、现代注册目录清单外 assets 文件、pending 重试、用户新增文件、损坏清单、旧版正例；实际 `E:\Shisui` 1.2.15 预检返回 OK，真实静默安装见第二节/第十三节。

### 可核验 pending 与中断恢复

- 新增 `write_pending.ps1`，记录 `version`、`target`、`previous_dir`、`previous_exe_sha256`、`previous_version`、`stage`；版本按完整值、目标目录按规范化绝对路径匹配。
- 阶段：`pre_payload` → `payload_done` → `retired` → `task_done`；成功后删除 pending，失败保留。
- 助手只允许 pending 当前 `payload-files.txt` 路径；中断后新增的未知用户文件仍拒绝；成功提交后清理 pending。
- 已覆盖“首次写入前、写新主程序后清单未齐、新卸载入口失败、跨目录退役失败”中的 pending 目标/版本/清单与中断重试合成用例。

**实测**：1.2.16 原位中断合成：先写 pending，再把 `Shisui.exe` 替换为新二进制，助手仍允许原址重试；新增 `user-extra.txt` 后拒绝。**真实 1.2.16 原位中断→修复→重试 = NOT_RUN**（无隔离 VM）。

### 退役与任务撤销

- 记录退役是否实际发生；任务迁移失败后执行 `-Undo` 并检查退出码。撤销成功 exit 4；撤销失败 exit 6，提示恢复件 `Uninstall.exe.retired-1.2.30`。
- 正常退役仍先于任务迁移；任务迁移前旧注册/快捷方式/任务未被清理。
- `retire_old_selftest.ps1` 覆盖成功、同目录、空前代、占用失败、`-Undo` 恢复，输出 `C2_RETIRE_SELFTEST_OK`。**真实任务 XML/撤销失败 = NOT_RUN**。

## 四、P1 · 冷缓存并发报价

- `data.rs` 增加按 `symbol|period|force` 的 single-flight：首个调用抓取，等待者复用同一结果；抓取异常也会唤醒等待者。
- 桌面 `compute_signals` 的 `SignalView.quote`、组合审阅、日报继续走 `holding_quotes`；持仓列表/排序/详情/研究页只读共享报价，技术序列仅技术指标。
- 单测 `quote_single_flight_reuses_one_successful_result`：首个受控等待，第二个消费者进入同一键；抓取计数保持 1，两者都得到 5 元。

**实测**：Rust 单测通过。**真实两条生产命令冷缓存 5/4 元合成传输 = NOT_RUN**：未在桌面 IPC/日报两个生产入口注入受控传输；当前为 single-flight 单元 + 渲染/UI 证据。

## 五、P2 定点回归

### B1 日期

- 增加 ISO 后数字边界：`2026-11-180` 判未知；`2026-1-1中`、`2026-11-中`、`202611180`、`2026-11-18Tgarbage`、`2026-02-31` 判未知；`20261118导出`、`截至2026-11-18中`、`2026-11-18 12:30:00` 保留。
- Rust 日期测试通过。

### A5 国债

- `bond_display` 与 `spread_assess` 共用同日近似去重（1e-9）；`2.50/2.5000000002` 视为重复，`2.50/3.50` 冲突；51%、未来、null 不回退；历史参考带日期。
- Rust `bond_display_rejects_future_out_of_range_duplicate_and_conflict` 通过。

### B2 来源

- 桌面与日报将 `NO_VALID_DATE` 呈现为“源可用，日期未知”，不归为失败；失败/回退源分别保留原因和缓存日期。
- 代码/静态；**真实供应商一侧失败/回退 = NOT_RUN**。

### 总览

- `renderOverview` 先独立处理持仓 loading/error，再处理行情；行情也失败时同时显示行情错误和持仓重试入口；成功读取空表才显示空仓。
- UI_REAL：隔离 `holdings.json` 替换为目录 → 总览显示读取错误、重试按钮；恢复后点击重试 → `ready`、5 行。失败时 `save_holdings` 由队列 canSave 拦截（attempt-10 已实测零增量，本轮代码未改该守卫）。

### A2 文件选择

- 当前文件选择器抛错时按 `runId` 显示错误、保留已有草稿、finally 解除 busy；旧代次仍丢弃。
- 动态重选入口在保存挂起时 disabled/事件守卫。
- **原生对话框旧返回/异常自动化 = UI_MOCK/NOT_RUN**。

### C3 发布负例

- 用健康旧 latest（1.2.29，包 SHA256 `38d5a091…`、24,464,419 字节、签名 128 十六进制字符）建立副本，再将新版本包目标 `Shisui-Setup-1.2.30.exe` 建成目录；生产发布入口拒绝，旧 latest/旧包字节与 SHA256 不变、签名仍 128 字符。
- 正向 `updates-1230-positive` 为 1.2.29→1.2.30 后继发布，latest/包/SHA/签名/构建提交一致。
- 测试使用隔离 `-DistDir`/`-UpdatesDir`/`-ExpectedCommit`；签名链为仓库既有测试链，最终候选保留既有内置公钥。

## 六、统一验证

| 项 | 结果 |
| --- | --- |
| `scripts/test.ps1` | TEST_OK |
| 版本一致性 | 1.2.30 / 1.2.30.0 通过 |
| Clippy | 通过（`-D warnings`） |
| Rust | **188 passed, 0 failed, 1 ignored** |
| Node | **58 passed, 0 failed**（holdings 36 / research 14 / view-guard 8） |
| 安装器自检 | C2_SELFTEST_OK、C2_MANIFEST_SELFTEST_OK、C2_CONFLICT_SELFTEST_OK、C2_RETIRE_SELFTEST_OK、SETUP_FLOW_SELFTEST_OK、RELEASE_CHAIN_SELFTEST_OK、PATH_GUARD_OK |
| 归档 | ARCHIVE_CHECK=OK；NO_TRAILING_NEWLINE；601 许可证；ECharts 5.5.1 / zrender 5.6.0 |

## 七、UI 证据

- `evidence/ui-real-holdings-1280x820-dark.png`：1280×820、DPR 1、五行 bottom 538/594/650/706/763。
- `evidence/ui-real-quote-sort-1280x820-dark.png`：共享价 5/4 与技术尾价 4/5 反向时，行序 159919(4.000) 在 510300(5.000) 前。
- `evidence/ui-real-detail-quote-1280x820-dark.png`：详情现价 5.000，页面含“报价截至 2026-11-20”“新浪K线（1 日）”。
- `evidence/ui-real-overview-load-failure-1280x820-dark.png`：总览读取失败 + 重试，恢复后 5 行。

## 八、NOT_RUN / 本机升级门槛

1. **INSTALL_REAL（部分完成）**：2026-11-21 在用户明确授权下完成本机 `E:\Shisui` 1.2.15→1.2.30 **静默安装器**升级，exit 0；安装后版本、SHA256、注册表、清单、卸载入口、快捷方式、任务和持仓均已核验。**干净用户全新安装、1.2.16 原位升级、含空格跨目录、真实卸载、任务 XML 前后对照、载荷/卸载入口/退役/任务/撤销故障注入及原址重试 = NOT_RUN**。
2. **1.2.15 的 App 内一键更新 = FAILED**：旧助手报 `Get-FileHash` 不可用；结果和日志保留。源码已改用 .NET SHA-256，但 1.2.30 之后的新版本一键链仍需 1.2.31+ 验证。
3. **真实 1.2.16 原位中断恢复**：仅合成 pending + 真实 1.2.16 二进制/归档清单助手测试；未走真实安装器。
4. **冷缓存两条生产命令合成传输**：仅 single-flight 单元 + UI 合成状态；未在桌面 IPC/日报两个入口注入 5/4 响应。
5. **A2 原生选择器**、**B2 真实供应商失败/回退**、**系统 125%/150% DPI**：NOT_RUN。
6. 真实 AI、生产签名、正式更新目录：按边界未执行。

**本机 1.2.15→1.2.30 静默升级：PASS（INSTALL_REAL）**；**完整安装矩阵与新版一键更新链：PENDING**。交付状态为 **IMPLEMENTED_WITH_VALIDATION_GAPS**，不声称 READY_FOR_INDEPENDENT_REVIEW。


## 十三、真实更新执行补记（2026-11-21）

### 更新前状态

- 安装：`E:\Shisui`，1.2.15，注册表 `DisplayVersion=1.2.15`。
- 真实更新源：`%APPDATA%\ashare-quant\updates`，原 latest 为 1.2.15。
- 备份：`E:\Shisui.backup-1.2.15-20261121-1655`；数据 `target/backup/attempt-11-data-20261121-1655`。

### 第一次 App 内一键更新（失败）

- 1.2.15 的 `check_update` 正确看到 1.2.30（签名/版本/路径通过）。
- 点击安装后，1.2.15 生成的更新助手在暂存校验阶段失败：
  `无法将“Get-FileHash”项识别为 cmdlet、函数、脚本文件或可运行程序的名称。`
- 失败结果保留：`evidence/update-result-old-helper-failure.json`；日志在 `%APPDATA%\ashare-quant\updates\update.log`。
- 结论：旧版助手的 PowerShell 模块依赖不可靠；不能宣称 1.2.15→1.2.30 的一键链成功。

### 修复

- `update.rs` 的助手改用 `System.Security.Cryptography.SHA256`，不再依赖 `Get-FileHash`。
- 安装器运行期 `check_install_conflict.ps1` / `write_pending.ps1` 同样改用 .NET SHA-256。
- 所有运行期 `.ps1` 保持 UTF-8 BOM；无 BOM 的中文脚本在 32 位 PowerShell 下会被误解析，实际导致过冲突预检 exit 2。
- 1.2.15 无 `.shisui-owned`/清单，新增 `legacy_1215_files.txt`（979 项）与真实 exe SHA256 `02c433d1…` 的可信识别，预检对实际 `E:\Shisui` 返回 OK。

### 第二次：最终候选静默安装（成功）

- 命令：`Shisui-Setup-1.2.30.exe /S`
- 安装器 **exit 0**。
- 安装后：`E:\Shisui\Shisui.exe` FileVersion=**1.2.30**，SHA256=`95ffef1bdc434871ff9c0b134d9537cfaa861400f36e9da897ba392c0b63fd10`。
- 注册表 `DisplayVersion=1.2.30`；`.shisui-owned/.shisui-files/.shisui-dirs`、`Uninstall.exe`、开始菜单/桌面快捷方式、`Shisui Daily Report` 任务均在。
- 持仓 `holdings.json` 升级前后 SHA256 均为 `3a31875d…`，数据未变。
- 真实更新源 latest 指向 1.2.30（SHA256 `eb4d2dc6…`，签名 128 十六进制字符）。
- 1.2.30 内 `check_update`：`available:false,current:1.2.30,latest:1.2.30,last_result:null`。
- 该成功入口是**静默安装器**，不是旧 1.2.15 的 App 内助手；1.2.30 已带修复后的助手，下一次更高版本可验证一键链。

### 仍未执行

- 干净用户全新安装 + 启动 + 卸载入口：NOT_RUN。
- 指定 1.2.16 正常原位升级/中断恢复：NOT_RUN。
- 1.2.30 之后的新版本一键更新签名→助手→重启闭环：NOT_RUN（需要 1.2.31+）。
- 真实卸载、任务 XML 前后对照、含空格跨目录、系统 125%/150% DPI：NOT_RUN。
- 生产签名/正式发布/远程标签：按边界未执行。

**本机 1.2.15→1.2.30 静默升级：PASS（INSTALL_REAL）**。  
**完整安装矩阵与新版一键更新链：PENDING**。整体状态仍为 **IMPLEMENTED_WITH_VALIDATION_GAPS**。
