# 原生安装/更新链去隐藏 PowerShell 验收记录（1.5.1.0 / v1.5.1）

> 状态：实现、全量门禁、发布构建与归档校验、**发布（v1.5.1）** 均已完成（2026-12-16）；发布后用户报告实测更新完成且本次未弹出报警（见 §7 用户实测反馈），其余 NOT_RUN 见 §7。
> 约定：只记录本轮实际执行且能看到输出的检查；未执行项明确标 `NOT_RUN`。版号按仓库既有四段约定落为 Cargo/tauri `1.5.1`、`installer/version.4th=0`（安装器/PE 四段 `1.5.1.0`；发布包和标签为 `Shisui-Setup-1.5.1.exe` / `v1.5.1`）。

## 1. 结论摘要

- **更新、安装、卸载与任务迁移的运行时链路不再调用 Windows PowerShell**：应用更新改由随包原生 Rust 助手 `shisui-setup-helper.exe update-agent` 执行；`setup.nsi` 的任务查询/迁移、进程存在检测、安装目录冲突预检、`.shisui-pending`、旧卸载入口退役/回滚与清单卸载全部改呼同一原生 helper 的对应子命令。
- **删除 5 个随包运行脚本**：`installer/task_migrate.ps1`、`check_install_conflict.ps1`、`write_pending.ps1`、`retire_old_uninstaller.ps1`、`uninstall_manifest.ps1`。
- **安全不变量保持**：已验签且冻结的版本/SHA-256、安装包暂存副本独占创建/重哈希/只读共享锁、等待旧主程序退出、安装器非 0 失败、安装后 FileVersion 与运行版本回读、失败写 `failed`、成功前不写 `success`、日志/结果落在 `%APPDATA%\ashare-quant\updates`。
- **门禁**：`scripts/test.ps1 -Smoke` → `TEST_OK` / `SMOKE_OK`；Rust 524 passed / 1 ignored（主程序 518 + helper 6）、Node 183 passed（9 套件）；7 项安装器自检全通过；静态守卫先红后绿。
- **隔离发布构建**：在独立目录执行 `installer/build_release.ps1` 通过 `ARCHIVE_CHECK=OK`、`RELEASE_OK`；归档内找到 `shisui-setup-helper.exe` 且其 SHA-256 与 payload/构建清单一致，归档 `*.ps1` 数为 0，`.shisui-files` 含 helper。
- **用户实测反馈**：发布后用户报告“刚刚更新了，本次未弹出报警”，并确认 GitHub Release 为 `v1.5.1`（真实环境用户报告，2026-12-16；详见 §7，未提供安全软件日志/更新入口）。
- **其余 NOT_RUN**：真实安装器 `/S` 与 `/UPDATEVIEW` 的逐步安装/原位升级/卸载证据（会写真实 HKCU/快捷方式/计划任务）、首次旧版助手转换证据、第二用户、正式代码签名/SmartScreen、降级演练。详见 §7。

## 2. 用户确认与版本

- 用户确认下一版版号：**1.5.1.0**；并明确“授权推送和发布”。
- 仓库既有版本规则：Cargo/tauri 为三段 `x.y.z`，`installer/version.4th` 为同 patch 修订段，0 表示普通三段发布（`build_release.ps1`/`check_versions.ps1` 的 `versionFull` 机制）。因此本轮：
  - `src-tauri/Cargo.toml` / `src-tauri/tauri.conf.json`：`1.5.1`
  - `installer/version.4th`：`0`
  - `installer/setup.nsi` 回退定义：`PRODUCT_VERSION=1.5.1`、`PRODUCT_VERSION4=1.5.1.0`、`PRODUCT_VERSION_FULL=1.5.1`
  - 安装包名：`Shisui-Setup-1.5.1.exe`；GitHub tag / Release：`v1.5.1`；Windows PE FileVersion/ProductVersion 四段：`1.5.1.0`。
- 已发布 1.5.0.2 及更早版本仍自带旧 PowerShell 助手：从这些版本升级到首个原生版本时，**首次**仍由旧版本自身启动旧助手；升级到本版本后的后续更新才走原生链路。

## 3. 修复前全链路清点（基线 `3a5c6f6`，1.5.0.2）

### 3.1 应用内更新助手

| 位置（基线 `3a5c6f6`） | 原实现 | 本轮替换 |
|---|---|---|
| `src-tauri/src/core/update.rs:703` | 在 updates 目录生成 `update_<pid>.ps1` 脚本 | 随包原生助手复制到 updates 目录（独占 `create_new`，随机名 `ShisuiUpdateAgent-<nonce>.exe`），由 `setup_helper_path` 定位已安装 helper |
| `src-tauri/src/core/update.rs:730` | `Command::new("powershell.exe")`（旧脚本内部再 `-WindowStyle Hidden`） | `Command::new(&agent).arg("update-agent")` + 参数 `-AppPid/-Installer/-Exe/-Version/-Sha256/-Result/-Log/-StagingDir` |
| `src-tauri/src/core/update.rs` 旧 `helper_script`（约 404–558 行） | PowerShell 等待进程/暂存副本/重哈希/只读共享/`Start-Process` 安装器/版本检查/结果/重启 | 对应 Rust `update_agent.rs`：`wait_for_app_exit`、`stage_installer`、`launch_installer`、`validate_installed_version`、`validate_runtime_version`、`verify_installed`、`write_result`/`log_line`/`restart_app` |

### 3.2 安装器/卸载/任务迁移（`installer/setup.nsi` 基线行号）

| 位置 | 原 PowerShell 调用（隐藏窗口：`-WindowStyle Hidden` 或 `nsExec` 子进程） | 原生替换 |
|---|---|---|
| `setup.nsi:278-279` | `task_migrate.ps1 -QueryOnly` | `.onInit` 提取 helper 并 `task-migrate -QueryOnly` |
| `setup.nsi:328,343`（安装 `CloseRunningApps`）；`696,711`（`un.CloseRunningApps`） | `powershell.exe ... Get-Process -Name Shisui/CangMou` | helper `process-exists -Name Shisui/CangMou`（Win32 Toolhelp32 快照，退出码 0/1） |
| `setup.nsi:419-427` | `check_install_conflict.ps1` + legacy 清单 | helper 内嵌 legacy 1215/1216 清单；`check-install-conflict -Root ... -Owned ... -LegacyOwned ... -PayloadList ... -PendingVersion ...` |
| `setup.nsi:470,472,509,537,575` | `write_pending.ps1 -Stage pre_payload/payload_done/retired/task_done` | `write-pending` 同名参数/阶段 |
| `setup.nsi:519-520,551` | `retire_old_uninstaller.ps1 -Apply/-Undo` | `retire-old-uninstaller`；采用不覆盖既有目标的 Win32 `MoveFileW`（替代会覆盖目标的 `std::fs::rename`） |
| `setup.nsi:759-762` | `task_migrate.ps1 -TargetExe ...` | `task-migrate -TargetExe "$INSTDIR\${PRODUCT_EXE}"`（`quick-xml` 解析/修改 XML，保留状态/触发器/参数语义） |
| `setup.nsi:843-844`（卸载） | `uninstall_manifest.ps1 ... -Apply` | 卸载器内嵌 helper 并 `uninstall-manifest -Root ... -FilesManifest ... -DirsManifest ... -Apply` |

### 3.3 随包脚本与测试/构建配套

- 删除：`installer/task_migrate.ps1`（205 行）、`check_install_conflict.ps1`（152 行）、`write_pending.ps1`（50 行）、`retire_old_uninstaller.ps1`（51 行）、`uninstall_manifest.ps1`（89 行）。
- 更新 `installer/build_release.ps1`：构建并拷贝 `shisui-setup-helper.exe`，校验 payload/归档 helper 哈希，`helper_exe_sha256` 写入构建清单，`.shisui-files` 含 helper；归档校验要求 helper 存在且哈希一致。
- 更新 `installer/check_versions.ps1`：检查 `setup.nsi` 的三类原生命令（`check-install-conflict`/`write-pending`/`retire-old-uninstaller`）全部传 `${PRODUCT_VERSION_FULL}`。
- 更新 7 个自检：`task_migrate_selftest.ps1`、`updateview_task_selftest.ps1`、`uninstall_manifest_selftest.ps1`、`retire_old_selftest.ps1`、`conflict_selftest.ps1`、`setup_flow_selftest.ps1`、`release_chain_selftest.ps1`；前 6 个按需调用 `SHISUI_HELPER_EXE` 指向的 debug helper，静态断言改查原生命令/源码锚点，不将原生非 0 误用为 PowerShell `catch`。
- 新增 `scripts/check_no_hidden_powershell.ps1`，接入 `scripts/test.ps1` 与 `.github/workflows/ci.yml`；CI 在安装器自检前执行 `cargo build --locked --bin shisui-setup-helper`。
- 新增 `src-tauri/src/bin/shisui-setup-helper/` 6 个源码文件；`Cargo.toml` 增加 `quick-xml = "0.42.0"` 直接依赖与 `windows` 的 `Win32_Storage_FileSystem` / `Win32_System_Diagnostics_ToolHelp` features（均为既有 lock/registry 缓存，不引入新包版本）。

### 3.4 范围外/允许保留的 PowerShell（白名单说明）

- 开发与 CI 工具仍是 PowerShell 脚本（`scripts/*.ps1`、`installer/*_selftest.ps1`、`installer/build_release.ps1`、`check_versions.ps1`、`publish_update.ps1` 等）；它们仅由开发者在终端/CI 主动运行，不随安装包分发、不在更新/安装/卸载运行时执行。`installer/payload/` 仅 `daily_report.cmd`、`README.txt`（命令只调 `Shisui.exe --report`），无 `.ps1`。
- `src-tauri/src/serve.rs`（基线 651、1071 等）中仍有测试代码调用 `powershell.exe` 构造独立 HTTP 客户端进程；位于 `#[cfg(test)]`，不进入发布运行路径，静态守卫范围不含该文件。若未来需要完全清零仓库中 PowerShell 字样，可另立测试工具迁移项。
- 静态守卫只扫描运行时文件，不把上述开发测试工具当运行时漏洞；运行时代码/安装脚本/载荷内无 `powershell.exe`、无 `WindowsPowerShell`、无 `.ps1` 随包。

## 4. 方案比较与选择

### 方案 A：取消独立助手，由安装器 NSIS 自身担任更新协调者

- 做法：应用校验清单后直接以 `/UPDATEVIEW` 启动安装器并退出；安装器在 `.onInit` 等阶段等待旧进程退出、重哈希暂存、写结果/日志、版本回读并启动新程序。
- 优点：少一个随包二进制；完全不需要应用侧再复制助手。
- 风险/代价：NSIS 脚本实现哈希/版本回读/等待/结果 JSON/业务日志能力弱且难单测；要把现有 5 个脚本/安装器语义再重写进 NSIS 指令；应用退出前与安装器接管之间存在空窗（谁保证安装器已启动、安装器被取消时的结果/回滚）；安装器进程本身还承担安装提交，失败路径容易与 `.shisui-pending`/退役回滚耦合；结果一致性与安全不变量难以用 Rust 单元测试锁定。

### 方案 B（采用）：随包原生 Rust helper，独立进程 `shisui-setup-helper.exe`

- 做法：一个 GUI 子系统（release 无控制台）的 Rust helper 二进制随安装包安装到 `$INSTDIR`；`update-agent` 子命令负责与旧 PowerShell 助手等价的协调职责，另 5 个子命令 + `process-exists` 复用给 NSIS 安装/卸载/迁移。应用只负责验签、冻结快照、独占复制 helper 并启动 `update-agent`，随后退出。
- 优点：完整保留旧助手作为独立进程不被 `taskkill /T` 波及的性质；字符串/哈希/版本/文件锁等逻辑可在 Rust 单元测试覆盖；所有脚本复用同一份经过 `cargo clippy`/Rust 单测的原生实现；NSIS 保持 `nsExec` 退出码约定，改动集中、可回退到 1.5.0.2 旧链路（发布包层面保留旧安装包与清单）。
- 风险与缓解：
  - 新增约 1–2 MB helper 二进制（本次归档 27,346,623 B 级安装包仍可接受）；由 build_release 哈希校验与归档检查锁定一致性。
  - 旧版本（≤1.5.0.2）首次升级仍运行旧 PowerShell 助手——记录为升级路径限制，无法在不改旧版本的情况下消除首次；第二次起走原生。
  - 同一用户主动攻击者仍可篡改同账户 updates 目录/终止进程；沿用旧威胁模型（同用户主动攻击不在范围内）。
  - 暂存目录由 `%TEMP%` 改为 `%APPDATA%\ashare-quant\updates`（由 `-StagingDir` 明确传入）：本机测试环境原生子进程写入 `%TEMP%` 被拒绝（AccessDenied），而 updates 目录是应用本来已写入并验证的私有数据目录。仍为 `create_new` 独占创建、随机名、写入后从暂存副本重哈希、以 `FILE_SHARE_READ` 只读共享锁定至安装结束并清理。

### 选择

采用 **方案 B**：与旧架构等价的安全不变量最完整、测试面最大、对 NSIS 行为回归最小；同一二进制同时消掉安装器/卸载/任务迁移中所有 PowerShell 调用。

## 5. 安全不变量与原生实现映射

| 不变量 | 原实现 | 原生实现（本轮） |
|---|---|---|
| 更新清单 Ed25519 验签、包 SHA-256、失败分类 | `update.rs::prepare_snapshot/verify_manifest` | 不变（`install_prepared` 仍走 `install_plan` 冻结 version/sha） |
| prepare 后清单可变但安装只用冻结值 | `PreparedSnapshot` + `install_plan` | 不变；`install_prepared` 只读 `plan.version`/`plan.sha256`，不重读 `latest.json` |
| helper 来源可信与不跟随重解析点 | 旧脚本独占写 updates 目录 | `setup_helper_path` 取当前 exe 目录的 `shisui-setup-helper.exe`；`write_new_file_exclusive` 用 `create_new`，随机名冲突只换名，不覆盖/不删除既有目标；读取/复制失败写 `failed` |
| 更新暂存副本哈希绑定 | PowerShell `ReadAllBytes` → `CreateNew` → 重算 SHA-256 → 比较 `$expectedSha` | `stage_installer`：读取清单冻结安装包 → `OpenOptions::create_new(true).share_mode(0)` 写入暂存 `.exe` → flush → 重新打开读全量重算 SHA-256 → 等于预期才继续；不一致删除暂存并拒绝 |
| 执行期间防替换 | `FileShare.Read` guard 持有到安装结束 | `stage_installer` 返回 `_guard` 只读共享句柄；`launch_installer` 等待安装器退出后才 `drop(_guard)`/删除暂存；新增单测断言 guard 未释放时删除失败 |
| 等待旧主程序退出，不误杀其他进程 | 旧 PowerShell 轮询 pid，>`30s` 仅强制结束该 pid | `wait_for_app_exit`：Toolhelp 快照查 pid；`Shisui.exe` 仍运行至多 30s，超时只 `OpenProcess(PROCESS_TERMINATE)` 终止该 pid；否则立即继续 |
| 更新进度可见，不隐藏执行 PowerShell | 旧助手以 `-WindowStyle Hidden` 启 PowerShell，再由脚本 `Start-Process` 安装器 | 应用/助手/安装器均为原生 GUI 或 nsExec 受控进程；`update-agent` 启动安装器参数 `/UPDATEVIEW`，保留可见进度条与文件展开日志；helper release 版用 `windows_subsystem = "windows"`（无控制台窗口） |
| 安装器成功与版本一致才写 `success` | 旧 PS 退出码、FileVersion、运行版本回读、`Write-Result "success"` 之后重启 | `launch_installer` 非 0 即 Err；`validate_installed_version`（FileVersion 前三段匹配且第 4 段 0）；再运行 `Shisui.exe --version-info <updates\shisui-version-<hex>.txt>`，`validate_runtime_version` 要求四段精确一致（缺失第 4 段按 0）；全部通过才 `write_result("success")`；失败写 `failed` 并尝试重启 |
| 错误/日志可追溯 | `update.log`、`update_result.json` UTF-8 | 同路径；时间戳为本地 RFC3339（修复了 `chrono` 格式化导致 panic 的缺陷）；日志记录 staging 路径/SHA、安装器退出码、FileVersion、runtime version/原因 |
| 安装器逐路径归属/冲突与重解析点防护 | `check_install_conflict.ps1` + 清单逐路径校验 | `conflict_check.rs` 嵌入 legacy 1216/1215 清单，保持 17 类冲突自检全部通过；`is_reparse` 检查每层组件；legacy 仅可信版本+哈希+清单组合放行 |
| 计划任务迁移只改路径/参数、语义保留 | `task_migrate.ps1` XML DOM | `task_migrate.rs`：quick-xml 解析；只对叶子为 `Shisui.exe`/`CangMou.exe` 的 `<Exec>` 改 Command，缺/空 Arguments 填 `--report`；保留 Enabled、触发器与其他字段；查询分类 not_found→0、存在→3、其他→4；`schtasks /Create /F` 非 0→5；写入临时 XML 为 UTF-16LE BOM（兼容 schtasks 原始输出声明 UTF-16 但字节为 ASCII/UTF-8 的缺陷） |
| 退役恢复不覆盖既有目标 | PowerShell `Rename-Item`（目标存在失败） | `rename_no_replace` 调用 Win32 `MoveFileW`（不带 REPLACE_EXISTING）；同名 `Uninstall.exe.retired-*` 已存在时退出 2 并保留旧入口；自检覆盖 |
| 卸载清单先全量预校验再删除、越界/重解析点拒绝 | `uninstall_manifest.ps1` | `uninstall_manifest_inner` 先校验两份清单全部路径、重复、类型冲突、每层 `is_reparse`，通过后才删除文件与空目录；错误 exit 1/2，成功/部分成功输出标记；自检覆盖无末尾换行、越界、目录冒充文件、文件冒充目录、预校验零删除 |
| pending 阶段身份保持 | `write_pending.ps1` 首次前代哈希锁定 | `write_pending_inner` 复用已有 pending 的 `previous_exe_sha256/previous_version`、非空 `previous_dir`；`stage=pre_payload` 才从实际前代 exe 计算；保留 UTF-8 无 BOM + `SetFileAttributesW(HIDDEN)` |
| 不留旧运行时脚本 | 5 个 `.ps1` 随包 | 已删除源码；归档解包 `*.ps1` 计数 0；静态守卫禁止这些文件名在 installer/installer payload 出现 |

## 6. 验证记录

### 6.1 测试先行（红 → 绿）

- 先新增静态守卫 `scripts/check_no_hidden_powershell.ps1`，实现前运行输出 `NO_HIDDEN_POWERSHELL_VIOLATION`（`update.rs`、`setup.nsi` 的 `powershell.exe`/`.ps1` 引用与 5 个旧脚本存在），脚本以非 0 拒绝；实现后再次运行：`NO_HIDDEN_POWERSHELL_OK`（退出 0）。
- 新增 helper Rust 单测 6 项并修复测试先暴露的边界：版本校验（安装后 FileVersion 前三段/第四段 0；运行版本四段精确）、暂存副本哈希不一致不执行且不遗留暂存文件、只读共享 guard 阻止删除至 drop、结果 JSON。另由 7 个安装器自检覆盖各子命令的旧行为矩阵。

### 6.2 全量门禁（`scripts/test.ps1 -Smoke`）

- 命令：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke -NodePath "C:\Users\31948\.dsh\dsh-runtimes\dsh-next-primary-runtime\dependencies\node\bin\node.exe"
```

- 结果：`TEST_OK`、`SMOKE_OK`；版本一致性 `OK`；`CARGO_PROFILE_GUARDS_OK`；`NO_HIDDEN_POWERSHELL_OK`。
- 安装器自检：`SETUP_FLOW_SELFTEST_OK`、`C2_SELFTEST_OK`、`UPDATEVIEW_SELFTEST_OK`、`C2_MANIFEST_SELFTEST_OK`、`C2_RETIRE_SELFTEST_OK`、`C2_CONFLICT_SELFTEST_OK`、`RELEASE_CHAIN_SELFTEST_OK`。
- Rust：`cargo clippy --offline --locked --all-targets -- -D warnings` 通过；`cargo test --offline --locked` 主程序 `518 passed; 0 failed; 1 ignored`，helper `6 passed; 0 failed`（合计 524 passed / 1 ignored）。
- Node：9 个套件合计 183 passed / 0 failed（11 个语法检查通过）；`smoke_release.ps1` 输出 `VERSION_INFO_OK 1.5.1`、`SERVE_*_OK`、`COMPASS_*_OK`、`SMOKE_OK`。
- 修复过程中额外验证：`cargo test` 首轮曾因 helper 暂存写入 `%TEMP%` 被拒（AccessDenied）失败；改为由 `-StagingDir`/结果目录指定 updates 目录后通过。`retire_old_selftest` 首轮暴露 `std::fs::rename` 在 Windows 替换了同名恢复件文件（旧 PowerShell 会拒绝），改为 `MoveFileW` 后退出码 2 且保留旧入口；同轮还修正 PS 5.1 空 `-PreviousDir` 参数和尾部反斜杠命令行转义对自检调用的影响。

### 6.3 隔离发布构建与归档核验

- 首次隔离构建（`build_release.ps1 -DistDir target\release-isolated-1c013e5`）失败于 `makensis: Bad text encoding: setup.nsi:25`：编辑后丢失 `setup.nsi` UTF-8 BOM；`9ee636e` 恢复 BOM 后重建通过（该失败与修复本身说明发布门禁有效）。
- `9ee636e` 隔离构建（1.5.0.2 版号，仅验证原生打包）：`RELEASE_OK`；`Shisui-Setup-1.5.0.2.exe` 27,346,623 B，SHA-256 `6d2aa49b46b123d8ab97dace9ef2dad5f5184ead37d3740700f559d0db412bbc`；payload exe SHA-256 `24a234d75d58e26de502c53608962ba2684e605919704c01ef2bb7a90ed241c8`；helper SHA-256 `139a9850fd4c3d2218a60b4c211ab48c7f342368896429787584a2ee3a3e09d6`；归档 `ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`、许可证 `shipped=355 copied=346 declared_only=9 build_only=21`。
- 归档解包逐项检查（独立目录 `target\release-isolated-9ee636e\extracted-check`）：`ARCHIVE_HELPER` 存在且 SHA-256 相同；`ARCHIVE_PS1_COUNT=0`；`.shisui-files` 同时包含 `Shisui.exe` 与 `shisui-setup-helper.exe`；动态清单直方 661 项。
- release GUI-subsystem helper 行为探测：`task-migrate -SelfTestQuery` 经重定向 stdout 捕获 `QUERY_CLASSIFY_OK`、exit 0；`update-agent` 以不正确模拟安装包（fake）启动：日志记录暂存 SHA-256 与 `/UPDATEVIEW` 启动参数，因不是合法可执行文件失败（`启动安装器失败... (os error 216)`），退出 1，写 `status=failed` 的 `update_result.json`，未写 success；暂存副本被删除。以上在隔离 `target\release-agent-probe` 等目录执行，未触碰真实更新源。
- 1.5.1 正式版号门禁（全量 `TEST_OK`/`SMOKE_OK`，见 §6.2）与正式发布构建结果见文末“发布记录”（构建在发布提交 `003b1f0` 上进行，构建时工作区干净）。

## 7. 未执行 / NOT_RUN 与复测步骤

### 用户实测反馈（真实环境，2026-12-16）

- 用户在发布后完成更新并反馈：“**刚刚更新了，本次未弹出报警。**”同时确认 GitHub Release 为 `v1.5.1`。这是真实用户环境对本次更新链路的报告：本次更新未复现此前“隐藏执行 PowerShell”弹窗告警。
- 边界：用户未提供安全软件名称/版本、当时更新入口（应用内“检查更新”或直接运行安装包）、更新前版本、`update.log`/`update_result.json` 或卸载验证；因此记录为**用户报告的实测通过**，不扩大为所有安全软件/静默安装/首次旧版转换的自动化证据。

### NOT_RUN（仍需复测的细项）

- 多安全软件/带日志的 HIPS 复测：用户已报告本次未弹窗告警；如需归档安全软件名称/版本与告警日志，建议在一次性测试机记录。
- 真实 NSIS 安装器 `/S` 静默安装与 `/UPDATEVIEW` 的逐步端到端证据（真实写 HKCU 卸载键/软件键、开始菜单/桌面快捷方式、计划任务、文件占用/取消/失败回滚）。本机本轮只做发布构建、归档检查和合成目录 helper 调用；未在本机运行会修改真实 profile/registry/task 的安装器。
- 真实 1.5.0.2（或更早旧版）→ 1.5.1 首次转换的具体证据（旧版自带助手触发；如用户此次从 1.5.0.2 升级，可补充其更新日志确认入口）；以及后续第二次更新是否走原生 `update-agent`。
- 降级/回滚演练（例如把 1.5.1 安装回 1.5.0.2 或从失败 pending 恢复）；第二 Windows 用户；正式 Authenticode 签名与 SmartScreen 信誉；GitHub Release 包在独立测试机的下载安装；真实在线/签名更新源的端到端 UI 点击日志。

### 复测步骤（建议在一次性 Windows 测试机/独立用户执行）

1. 在测试机安装**旧版 1.5.0.2**，启用 HIPS 弹窗/进程命令行监控；确认旧版仍会出现旧 PowerShell 助手行为（作为基线）。
2. 用本版 `Shisui-Setup-1.5.1.exe` 正常升级到 1.5.1（或按发布后的本地更新源 `latest.json` 在“设置 → 关于 → 检查更新”点击安装），观察不出现隐藏 PowerShell 告警，能看到安装器 `/UPDATEVIEW` 进度条/文件展开日志。
3. 升级完成重启后检查“关于”显示 `1.5.1`（PE 四段 `1.5.1.0`）；核对 `%APPDATA%\ashare-quant\updates\update.log` 出现 `staged installer ... sha256=...`、`installer exited code=Some(0)`、`installed FileVersion=`、`runtime reported version=1.5.1`、`update_result.json` 为 `success`。
4. 从 1.5.1 再升级到下一测试版本（或重放同一更新源流程），确认第二次起由 `shisui-setup-helper.exe update-agent` 原生链路执行且无 PowerShell 进程。
5. 在测试机运行 `/S` 静默安装、卸载；确认清单卸载只删除 `.shisui-files` 内路径、保留用户文件、`Uninstall.exe` 退役/回滚和任务路径迁移结果符合预期；结束后检查 HKCU 键、快捷方式、计划任务无残留（或按设计保留）。
6. 记录复测日期、安全软件名称/版本、日志与结果文件；若失败，保留 `%APPDATA%\ashare-quant\updates\update.log` 与 `update_result.json`。

## 8. 发布记录（发布后回填）

- **发布提交**：`003b1f0`（`003b1f0fcd03554fa05e5d94fb06c46a1fd252fd`，`chore(release): prepare 1.5.1.0 (v1.5.1)`），发布构建时工作区干净（`SOURCE_CLEAN=True`）。
- **正式构建产物**（`dist`）：`Shisui-Setup-1.5.1.exe`，27,347,309 字节，SHA-256 `0e803cb0d3ee116631e77b4eb6782af9a756e46ae916ac99677f2cd4ed456793`；`build-manifest-1.5.1.json` 记录同一哈希/大小、内嵌主程序 SHA-256 `fcc3855b603730d481c4913d3b75a3f6f1da9a0220eb01e6d56064650d6be990`、原生 helper SHA-256 `7587cf378616d680327357faf9f06eac550c8f285ac316e646008d8eef115922`；`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`、`LICENSE_SHIPPED_CRATES=355`。安装器 FileVersion `1.5.1.0`，payload 主程序 FileVersion `1.5.1`。
- **本机已签名更新源**：`installer/publish_update.ps1 -ExpectedCommit 003b1f0... -DistDir target\publish-dist-1.5.1` 成功；`%APPDATA%\ashare-quant\updates\latest.json` 已原子切换到 `version="1.5.1"`、`file="Shisui-Setup-1.5.1.exe"`、`sha256=0e803cb0...`、`setup_size=27347309`、`build_source_commit=003b1f0...`，Ed25519 签名 128 hex；目标目录中安装包副本存在且实测 SHA-256 与清单一致。
- **远端推送**：`git push origin main` 成功（`3a5c6f6..003b1f0`）；annotated tag `v1.5.1`（tag 对象 `f6f4b9991c02f19b74971c687ca7c142bcc0905b`）已推送并指向 `003b1f0`。
- **GitHub Release**：`https://github.com/xiu-xinba/shisui/releases/tag/v1.5.1` 已发布（非 draft、非 prerelease；`releases/latest` API 返回 `v1.5.1`）；资产 `Shisui-Setup-1.5.1.exe` 27,347,309 字节，GitHub digest `sha256:0e803cb0d3ee116631e77b4eb6782af9a756e46ae916ac99677f2cd4ed456793`，下载地址 `https://github.com/xiu-xinba/shisui/releases/download/v1.5.1/Shisui-Setup-1.5.1.exe`。
- **GitHub Actions**：push 触发的 CI run `49755961943`（`https://github.com/xiu-xinba/shisui/actions/runs/49755961943`，head `003b1f0`）**成功**（`conclusion=success`，job `test` 用时 6m38s；版本一致性、Cargo profile 守卫、运行时隐藏 PowerShell 守卫、原生 helper 构建、许可证检查、7 项安装器自检、clippy、Rust tests、artifact build、runtime smoke、全部前端语法与 Node 测试步骤均通过；仅有 Node.js 20 actions 弃用注解，非阻断）。
- **发布后文档提交**：`7e71b3a`（docs(release): record v1.5.1 publication and CI results）已推送至 `main`；其 push 触发的 CI run `49757440696`（`https://github.com/xiu-xinba/shisui/actions/runs/49757440696`）**成功**。GitHub Release 说明中的验收记录链接已改指向 `main` 最终版。
- **用户实测反馈（2026-12-16，发布后）**：用户报告“刚刚更新了，本次未弹出报警”，并确认 GitHub Release 为 `v1.5.1`；详见 §7。该反馈覆盖本次真实环境更新未弹窗告警；其余人工细项仍为 NOT_RUN。
- **其余仍为 NOT_RUN 的发布外验证**：§7 所列真实安装器 `/S`、原位升级/卸载逐步证据、首次旧版助手转换具体证据、第二用户与正式代码签名；发布、本地门禁及用户“未弹窗”反馈不替代这些人工细项。


## 9. 相关提交

- `1c013e5`：`feat(update): replace hidden PowerShell helpers with native setup helper`（26 files，新增 helper/守卫，移除 5 个 `.ps1`，NSIS/自检/打包/CI）。
- `9ee636e`：`fix(installer): restore UTF-8 BOM on setup.nsi for NSIS`（修复隔离构建暴露的 `makensis` 编码失败）。
- 本轮版本/文档提交：`chore(release): prepare 1.5.1.0 (v1.5.1)`（版本文件、CHANGELOG、README、PLAN、本记录）。
- 发布后文档提交：`7e71b3a`（docs(release): record v1.5.1 publication and CI results）；本次用户实测反馈回填为后续文档提交。
