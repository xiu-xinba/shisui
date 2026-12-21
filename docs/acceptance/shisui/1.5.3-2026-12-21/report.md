# v1.5.3 发布验收记录（1.5.x 小版本，不占用 1.6.0）

- 日期：2026-12-21（Asia/Shanghai）
- 发布版本：**1.5.3**（Cargo/tauri `1.5.3`；`installer/version.4th=0`；安装器/PE 四段 `1.5.3.0`；Web 预览 `1.5.3-web`；包 `Shisui-Setup-1.5.3.exe`；tag `v1.5.3`）。
- 路线图声明：本次为 **1.5.x 小版本（patch）**，包含上证50 最小研究卡（只读 + 15 列手工财报 CSV 导入）及全面审查 **40 项修复（P0 1 / P1 22 / P2 17）**，**不占用、也不宣称完成原 `1.6.0` 路线图**（`docs/PLAN.md` §8 仍为 11 项 `[ ]`；剩余 7 项 P3 暂缓）。
- 状态：**已发布（2026-12-21）**：版本准备、门禁验证、构建与归档核验、Release 冒烟、push/CI、正式更新源签名发布与独立 OpenSSL 验签、annotated tag `v1.5.3`、GitHub Release 上传与回下校验均已完成。

## 1. 发布准备提交与 CI

- 发布前代码基线：`9c4e018fa7fe8a91f05a2ef54ef0a1ff8e39d743`（GitHub Actions CI run `50648098674` success 8m25s）。
- 发布准备提交：`de387ea350bb1f9cb04acf75768db3d6c33551a7`（`chore(release): prepare 1.5.3`）：升级 `Cargo.toml`/`Cargo.lock` 根包/`tauri.conf.json`/`setup.nsi` 回退值至 `1.5.3`（`version.4th=0`，`setup.nsi` UTF-8 BOM `EF BB BF` 完好）、`web-adapter.js`/`web-fixtures.js`/`tests/bridge.test.js` 至 `1.5.3-web`，同步 `CHANGELOG.md`/`README.md`/`docs/PLAN.md`。
- 脚本实测修复提交：`7f81ae5181115a652a412e3512acf94e2295d6cf`（`fix(installer): quote --version-info path and normalize integrity in release scripts`）：首次运行 `build_release.ps1` 时捕获 `Start-Process -ArgumentList` 未给含空格路径加引号导致 `--version-info` 输出路径被截断（`os error 5`）；同步修复 `build_release.ps1` 与 `publish_update.ps1` 的引号与 `icacls /setintegritylevel Medium` 归一，通过 `check_versions.ps1`、`NO_HIDDEN_POWERSHELL_OK` 与 `RELEASE_CHAIN_SELFTEST_OK`。
- Debug 全量门禁（隔离 `$env:APPDATA`，基于 `de387ea`）：`scripts/test.ps1 -Smoke` 通过 — `check_versions.ps1` OK（`1.5.3` / `1.5.3.0` / `1.5.3-web`）、`CARGO_PROFILE_GUARDS_OK`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、全部 7 项安装器自检 + `PATH_GUARD_OK`、`clippy -D warnings` 退出 0、Rust **`shisui` 586 passed / 0 failed / 1 ignored** + **`shisui-setup-helper` 16 passed / 0 failed**（合计 602 passed）、Node **11 `node --check` + 10 套件 209 passed / 0 failed**、`VERSION_INFO_OK 1.5.3`、`SMOKE_OK`、`TEST_OK`。
- 云端 CI（`origin/main` 推送 `9c4e018..7f81ae5`）：GitHub Actions CI run **`50650780601`**（`https://github.com/xiu-xinba/shisui/actions/runs/50650780601`，`headSha = 7f81ae5181115a652a412e3512acf94e2295d6cf`）结论 **`success`**（job `test` 8m36s，全部步骤通过）。

## 2. 正式构建与 Release 二进制冒烟

- 构建命令：`installer/build_release.ps1` → **`RELEASE_OK`**，`BUILD_SOURCE_COMMIT=7f81ae5181115a652a412e3512acf94e2295d6cf`，`SOURCE_CLEAN=True`，`ARCHIVE_CHECK=OK`（`ARCHIVE_LICENSE_FILES=643`、`INSTALL_FILES=652`、`ARCHIVE_MANIFEST_EOF=NO_TRAILING_NEWLINE`）。
- 正式产物：
  - `dist/Shisui-Setup-1.5.3.exe`：**27,576,564 B**，FileVersion **`1.5.3.0`**，SHA-256 **`3cbed5ed29f90ed077e962d36733980da5b536e6a29098c14b983f0f27b17c22`**
  - `dist/build-manifest-1.5.3.json`（version `1.5.3`、commit `7f81ae51...`、`source_clean = true`、`archive_check = OK`）
  - 内嵌/Payload `Shisui.exe`：FileVersion **`1.5.3`**，SHA-256 **`9337c11407fbeb9cc244bfab5691fbb50b4d2ac789177da9de62fa767706fffe`**
  - 内嵌/Payload `shisui-setup-helper.exe`：SHA-256 **`ccff5be793fdb6d0693fc03008cc1d2938080f74e47131623a92448895a76c35`**
  - 许可证统计：`shipped=355`（`copied=346`、`declared_only=9`、`build_only=21`）；ECharts `5.5.1` / zrender `5.6.0`
- Release 二进制冒烟（`scripts/smoke_release.ps1 -ExePath src-tauri\target\release\shisui.exe`，隔离 `$env:APPDATA`）：
  - `SMOKE_EXE src-tauri\target\release\shisui.exe sha256=9337c11407fbeb9cc244bfab5691fbb50b4d2ac789177da9de62fa767706fffe`
  - `VERSION_INFO_OK 1.5.3`、`SERVE_NO_DATA_DIR_REJECTED`、`SERVE_REAL_APPDATA_REJECTED`、`SERVE_DATA_DIR_IN_USE_OK`、`SERVE_SECURITY_HEADERS_OK`、`SERVE_UNAUTHORIZED_401_OK`、`SERVE_FORBIDDEN_ORIGIN_403_OK`、`SERVE_UNCHECKED_SAVE_REJECTED`、`SERVE_HOLDINGS_CAS_OK`、`SERVE_QUOTE_SHORT_CACHE_5_OK`、`COMPASS_NOT_RUN_OK`、`COMPASS_INVALID_OK`、`COMPASS_LEGACY_INVALID_OK`、`COMPASS_VALID_OK`、`SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`
  - **`SMOKE_OK`**

## 3. 正式更新源签名发布与独立验签

- 隔离试发布预检（`target\release-1.5.3\updates-dryrun`）：`published v1.5.3`、`PUBLISHED_COMMIT=7f81ae51...`，OpenSSL 独立验签 `Signature Verified Successfully`。
- 正式发布至 `%APPDATA%\ashare-quant\updates`（使用仅含 1.5.3 的隔离 `-DistDir`，保留历史安装包与更新日志）：
  - 命令：`installer/publish_update.ps1 -ExpectedCommit 7f81ae5181115a652a412e3512acf94e2295d6cf -DistDir <isolated> -Notes <UTF-8 中文说明>`
  - 结果：`published v1.5.3`，`PUBLISHED_COMMIT=7f81ae5181115a652a412e3512acf94e2295d6cf`
  - 更新目录 `Shisui-Setup-1.5.3.exe`：大小 `27,576,564 B`，SHA-256 `3cbed5ed29f90ed077e962d36733980da5b536e6a29098c14b983f0f27b17c22`（与构建产物完全一致）
  - `%APPDATA%\ashare-quant\updates\latest.json` SHA-256：`64bffdef36a692d82aaf309d648ea6ae84d33cad8b938c85ec95e6912cf0d639`
  - OpenSSL 独立 Ed25519 验签（对照内置 `src-tauri/update_signing_pub.hex`，重建 `shisui-update-v1\n{version}\n{file}\n{sha256}\n{notes}`，payload SHA-256 `afac9bbdc34a08d792b9334a181711045cdc1c1bc5879117e7abf4114010d67f`）：退出码 **`0`**，**`Signature Verified Successfully`**

## 4. Tag、GitHub Release 与回下复核

- Annotated tag `v1.5.3` 已创建并推送：标签对象 `5d5b122abd5c1eef4299eb7e07bbce174bac308a` → 构建提交 `7f81ae5181115a652a412e3512acf94e2295d6cf`。
- GitHub Release：`https://github.com/xiu-xinba/shisui/releases/tag/v1.5.3`，标题「拾穗 v1.5.3 · 上证50 最小研究卡与全面审查修复」，`isDraft=false`、`isPrerelease=false`，标记为 **`Latest`**。
- 上传资产 `Shisui-Setup-1.5.3.exe`：GitHub API `size=27576564`、`digest=sha256:3cbed5ed29f90ed077e962d36733980da5b536e6a29098c14b983f0f27b17c22`、`state=uploaded`；通过 `gh release download v1.5.3` 回下并复算，大小 `27,576,564 B`、SHA-256 `3cbed5ed29f90ed077e962d36733980da5b536e6a29098c14b983f0f27b17c22`（`RELEASE_DOWNLOAD_VERIFIED_OK`）。

## 5. 明确 `NOT_RUN` 与边界

- **真实 Tauri / WebView2 GUI 点检与视觉截图**：新版本尚未在真实桌面壳内完成人工点检与截图，保持 `NOT_RUN`。
- **真实 1.5.2 → 1.5.3 应用内 `/UPDATEVIEW` 升级**：待用户在已安装的 1.5.2 桌面端执行「设置 → 检查更新」并留存 `update.log` / `update_result.json` 复核。
- **真实 NSIS `/S` 静默安装/升级/卸载/回滚与第二用户矩阵**：未在隔离 Windows VM 执行，保持 `NOT_RUN`。
- **真实公网供应商联调**：保持 `NOT_RUN`。
- **剩余 7 项 P3 审查发现、`docs/PLAN.md` §8（11 项 `[ ]`）与账本 `A-01`**：保持原状态未变更。

## 6. 用户实测补记（2026-12-21）

- 性质与来源：**用户实测 + 本机只读核对**（只读读取注册表与更新日志/结果，未写入任何用户数据目录文件）；用户反馈从 `1.5.2` 桌面版应用内升级到 `1.5.3` 完成。
- 注册表卸载项（只读）：`DisplayVersion=1.5.3.0`，`InstallLocation=E:\Shisui`。
- `%APPDATA%\ashare-quant\updates\update.log` 关键序列（18:26:25–18:26:34，全程约 8.5 秒，路径脱敏）：

```text
[2026-12-21T18:26:25.686+08:00] update-agent started app_pid=14356 target=1.5.3 installer=%APPDATA%\ashare-quant\updates\Shisui-Setup-1.5.3.exe
[2026-12-21T18:26:26.509+08:00] app process exited or is no longer Shisui.exe
[2026-12-21T18:26:26.552+08:00] staged installer %APPDATA%\ashare-quant\updates\Shisui-Setup-<32hex>.exe sha256=3cbed5ed29f90ed077e962d36733980da5b536e6a29098c14b983f0f27b17c22
[2026-12-21T18:26:26.553+08:00] starting installer ... ["/UPDATEVIEW", "/D=E:\\Shisui"]
[2026-12-21T18:26:34.195+08:00] installer exited code=Some(0)
[2026-12-21T18:26:34.198+08:00] installed FileVersion=1.5.3.0 target=1.5.3
[2026-12-21T18:26:34.227+08:00] runtime reported version=1.5.3 target=1.5.3
[2026-12-21T18:26:34.227+08:00] update verified; writing success result -> restarting app
```

- `%APPDATA%\ashare-quant\updates\update_result.json`：`{"message":"更新完成，正在重启应用。","status":"success","version":"1.5.3"}`。
- 发布文档提交 CI：`ba45fba` 触发的 GitHub Actions run **`50687358806`**（`https://github.com/xiu-xinba/shisui/actions/runs/50687358806`）结论 **`success`**。
- 边界（仍保持 `NOT_RUN`）：本次覆盖单次 `1.5.2 → 1.5.3` 应用内 `/UPDATEVIEW` 原位升级，不含更新窗口逐步截图、`/S` 静默安装/卸载矩阵、跨目录升级回滚、第二用户权限与公网数据源实测。
