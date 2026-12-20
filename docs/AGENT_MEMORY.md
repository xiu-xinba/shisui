# 拾穗更新机制 · Agent 记忆（历史记录）

> [!WARNING]
> **历史文档声明（2026-12-19）**：下文 §1/§4/§5/§6/§7 保留的是 **2026-11-21（1.2.30）** 的历史操作记录，**不再代表当前 1.5.2 实现**：
> - 运行期更新/安装/迁移/冲突预检已全部改为原生 Rust 二进制 `shisui-setup-helper.exe`（位于 `src-tauri/src/bin/shisui-setup-helper/`），原 5 个运行期 `.ps1` 脚本（`task_migrate.ps1`、`check_install_conflict.ps1`、`write_pending.ps1`、`retire_old_uninstaller.ps1`、`uninstall_manifest.ps1`）已移除。
> - 安装器使用可视进度模式（`/UPDATEVIEW`），不再使用旧版 PowerShell 静默助手。
> - 当前版本、构建/测试与发布流程以 `README.md`、`installer/UPDATE_SIGNING.md` 和 `scripts/test.ps1` 为准。

> 来源：Zcode 项目记忆 `C:\Users\31948\.zcode\cli\memories\projects\just-a-demo-135dd444c9780061\memory\one-click-updater.md`、`installer-upgrade-requirements.md`、`versioning-release-policy.md`、`ascii-paths-preference.md`，以及 2026-11-21 本机真实更新记录。
> 本文件供后续会话快速恢复上下文；不是用户文档。

## 1. 更新通道（关键事实）

- 拾穗**没有远程更新服务器**。软件只读取本机：
  ```text
  %APPDATA%\ashare-quant\updates\latest.json
  ```
- 清单字段：`version`、`file`、`sha256`、`notes`、`signature`。
- 安装包必须和 `latest.json` 在**同一个 updates 目录**。
- 清单用 Ed25519 签名；内置公钥在 `src-tauri/update_signing_pub.hex`（当前 `1da30ed897643208b85268f86028a326ce87dcf9929a3bc8fc2e12248211273e`）。
- 私钥默认：`%USERPROFILE%\.shisui\update-signing-key.pem`；**绝不入库、绝不外传**。
- 检查更新比较版本；安装前校验版本、文件名、路径、SHA-256 和签名。
- 一键更新由独立 PowerShell 助手执行：等待主程序退出 → 暂存安装包并再次校验 SHA-256 → `安装器 /S` → 校验安装后 exe FileVersion → 重启。
- 首次升级到带更新器的版本仍需手动安装一次；之后走本机 updates 目录。
- 正式发布前必须构建、签名、写正式 updates 目录；仅把包放在 `target/test-tmp` 或隔离 `APPDATA` 不会被安装版看到。

## 2. 标准发布/更新命令

构建（干净代码提交）：

```powershell
$Repo = 'D:\Desktop\code\just a demo\ashare-quant-tauri'
powershell -NoProfile -ExecutionPolicy Bypass -File "$Repo\installer\build_release.ps1" `
  -DistDir "$Repo\target\release dist <version>-<attempt>"
```

发布到本机真实更新目录：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "$Repo\installer\publish_update.ps1" `
  -ExpectedCommit '<40 位构建提交>' `
  -DistDir "$Repo\target\release dist <version>-<attempt>" `
  -UpdatesDir "$env:APPDATA\ashare-quant\updates" `
  -Notes '<更新说明>'
```

发布脚本会：
- 校验 `Cargo.toml`、安装包/内嵌 payload 版本；
- 校验构建清单绑定的提交、包 SHA-256、内嵌 exe；
- 签名 `latest.json`；
- 原子切换，同版本不同哈希拒绝覆盖。

## 3. 版本与路径策略

- 默认只递增 patch：`1.2.29 -> 1.2.30`；无重大内容不升 minor/major。
- **四段小步更新（2026-11-23 用户决策）**：微小内容轮（单页打磨、小修、文案/样式）不动三段位，改第四段发布——`1.3.10 -> 1.3.10.1 -> 1.3.10.2`。第四段存于 `installer/version.4th`（0 = 普通三段版；发布 .N 前把它改成当前序号）：
  - `build.rs` 编译进 `SHISUI_VERSION_4TH`；`core::update::current_version()` 拼出真实运行版本（check/prepare/install 与侧栏 AppStatus.version 都用它）——**.N 安装后应用必须报四段，否则会永远提示有更新**。
  - `build_release.ps1`：包名/清单名用四段（`Shisui-Setup-1.3.10.1.exe`、`build-manifest-1.3.10.1.json`，manifest 带 `version`=四段 + `version_short`=三段）。
  - `publish_update.ps1`：包名版本段与 Cargo 基线「前三段一致」即可；FileVersions 走规范化四段比较；latest.json 的 version = 四段原样。
  - 功能/修复轮（三段递增）时把 `version.4th` 归零。
- 安装目录、可执行文件、计划任务用 ASCII；用户可见标题/快捷方式可中文。
- 数据目录 `%APPDATA%\ashare-quant` 完全不动；升级必须保留持仓、配置、报告、Key。
- 安装器必须自动读取旧安装位置，原位升级；不要要求用户重选目录。
- 回归链路：同品牌旧版→新版（运行中）、旧品牌 CangMou→新版、全新安装→卸载；确认数据不受影响。

## 4. 本轮真实更新记录（2026-11-21）

- 更新前安装：`E:\Shisui`，版本 **1.2.15**，注册表 `DisplayVersion=1.2.15`。
- 备份：
  - 安装目录：`E:\Shisui.backup-1.2.15-20261121-1655`
  - 数据：`target\backup\attempt-11-data-20261121-1655`
  - 失败候选/旧清单：`target\backup\real-updates-*`
- 真实更新源：`C:\Users\31948\AppData\Roaming\ashare-quant\updates`。
- 最终候选：**1.2.30**，构建提交 `40f628cd15d25b471d0ae9409ecc2fff0b0b88f1`，包 SHA256 `eb4d2dc6c2590718f7a498aede22253a57f7140133a901d5e1da03e10bb9117b`。
- 实际结果：**1.2.15 → 1.2.30 静默安装成功**，安装器 exit 0；注册表 `DisplayVersion=1.2.30`；`holdings.json` 哈希与备份一致；快捷方式、任务、卸载入口存在。
- 第一次通过 1.2.15 的 App 内一键更新失败：旧助手报 `Get-FileHash` 不是 cmdlet。根因是旧版助手/安装器运行环境对 PowerShell 模块依赖不可靠；本轮已把更新助手和安装器运行期哈希改为 .NET `System.Security.Cryptography.SHA256`。
- 1.2.30 已安装，后续更新会使用修复后的助手。
- 当前更新源 latest 指向 1.2.30；`check_update` 返回 `available:false,current:1.2.30,latest:1.2.30`。
- `update_result.json` 里可能残留旧助手失败记录；它不是本次静默安装的结果，排查时不要误判。

## 5. 运行期脚本注意事项

- 所有会被 NSIS/PowerShell 5.1 直接执行的 `.ps1` 必须保存为 **UTF-8 with BOM**；无 BOM 的中文脚本在 32 位 PowerShell 下可能解析失败。
- 不要依赖 `Get-FileHash` 等模块自动加载命令；运行期助手用 .NET SHA-256。
- 安装器预检 `check_install_conflict.ps1` 需要同时拿到 `legacy_1215_files.txt` / `legacy_1216_files.txt`；1.2.15 无 `.shisui-owned`/清单，靠注册路径 + 唯一 exe 哈希 + 979 项清单识别。
- 安装器失败码：载荷 5、新卸载入口 3、退役 2、任务迁移 4、撤销失败 6、冲突 2。
- 发布负例要使用隔离 `-DistDir`/`-UpdatesDir`/`-ExpectedCommit`，不要污染正式 updates 目录。
- 真实安装/升级/卸载只在隔离 VM 或用户明确授权的宿主机执行；宿主机操作前必须备份安装目录和数据。

## 6. 当前本机状态（2026-11-21）

- 已安装：`E:\Shisui\Shisui.exe`，**1.2.30**，SHA256 `95ffef1bdc434871ff9c0b134d9537cfaa861400f36e9da897ba392c0b63fd10`。
- 真实更新源：`%APPDATA%\ashare-quant\updates\latest.json` → 1.2.30。
- 最近真实安装：静默安装器 `/S` exit 0；不是通过旧 1.2.15 App 内助手完成的。
- 后续若要验证一键更新，需要一个新的更高版本（如 1.2.31）和新的签名清单；不能用同版本反复安装来冒充更新链。

## 7. 相关代码

- `src-tauri/src/core/update.rs`：检查、验签、助手脚本、安装。
- `installer/publish_update.ps1`：构建产物发布/签名。
- `installer/check_install_conflict.ps1`：安装归属/冲突预检。
- `installer/write_pending.ps1`：pending 状态。
- `installer/setup.nsi`：安装阶段、失败码、旧品牌清理。
- `installer/legacy_1215_files.txt` / `legacy_1216_files.txt`：旧版归属清单。
