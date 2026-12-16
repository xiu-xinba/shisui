# v1.5.2 发布验收记录（1.5.x 小版本，不占用 1.6.0）

- 日期：2026-12-16（Asia/Shanghai）
- 发布版本：**1.5.2**（Cargo/tauri `1.5.2`；`installer/version.4th=0`；安装器/PE 四段 `1.5.2.0`；包 `Shisui-Setup-1.5.2.exe`；tag `v1.5.2`）。
- 路线图声明：本次为 **1.5.x 小版本（patch）**，不占用/不宣称完成原 `1.6.0` 路线图（沪深300 完整域、历史成分官方源、全量自动化等仍未完成，PLAN §8 保持未勾选）。
- 状态：**已发布（2026-12-16）**：版本发布准备、隔离迁移演练、构建/核对、push/CI、本地更新源签名发布、tag 与 GitHub Release 均已完成。

## 1. 发布前保险：真实库只读复制 + 隔离 v2→v3 迁移演练

- 真实数据目录：`%APPDATA%\ashare-quant`；源库 `shisui.db`（2,306,048 B，SHA-256 `65d4fb26305f51af21e78add4836e88a6a92e23fd61b93c14e9dc0fb90fa633a`）。演练全程未以写方式打开真实库，未对真实目录运行迁移；仅复制到 `target/release-1.5.2/migration-drill/shisui.db`。
- 演练使用实现完成后的新代码二进制（`src-tauri/target/debug/shisui.exe`，AGENTS 中当前代码）在隔离 `--data-dir target/release-1.5.2/migration-drill` 上以 `--sync-research --sources drill-noop --as-of 2026-12-16` 打开数据库触发迁移；`drill-noop` 为未知来源，不发起任何网络请求，仅作为打开/迁移触发器；命令退出码 1 对应 `UNKNOWN_RESEARCH_SOURCE` 报告，不是迁移失败。
- **迁移前（副本只读检查）**：`PRAGMA integrity_check = ok`；`schema_migrations = [1 @ 2026-12-14T18:23:53+08:00, 2 @ 2026-12-16T14:33:50+08:00]`；表：`etf_daily_nav` 7232、`index_daily` 8097、`index_valuation` 535、`macro_series` 1724、`stock_financials` 0、`portfolio_ledger` 0、`sync_watermark` 17（`schema_migrations` 2、`sqlite_sequence` 0）。
- **迁移后**：`integrity_check = ok`；`schema_migrations = [1, 2, 3 @ 2026-12-16T20:56:15+08:00]`；既有表行数全部保持与上相同（无丢失）；新表 `stock_financials_versions`、`index_constituents`、`index_weights`、`etf_share_daily`、`stock_daily_adj`、`index_breadth_daily`、`announcements` 均为 0 行（与源库空 `stock_financials` 相符）。
- **备份生成**：`target/release-1.5.2/migration-drill/shisui.db.pre-v3.bak`，2,240,512 B，SHA-256 `67bd88d6c24421dd0602b069c4e554022eccd73ee8a355925ea8befd20c77119`；独立只读校验 `integrity_check = ok`，`schema_migrations=[1,2]`。
- **回滚验证**：将 `shisui.db.pre-v3.bak` 复制到 `target/release-1.5.2/rollback-drill/shisui.db` 并只读校验，`integrity_check=ok`、`schema_migrations=[1,2]`、SHA-256 与备份一致；回退步骤：停应用/`--serve` → 用 `shisui.db.pre-v3.bak` 恢复 `shisui.db`（停库后复制，WAL/SHM 按 SQLite 约定处理）→ v2 程序打开。v3 前被 v2 覆盖的旧修订版本不可恢复，v3 起点前的 `knowledge_cutoff` 查询显式 `PIT_PARTIAL_RESTATEMENTS_BEFORE_V3`。
- **源库未触碰证明**：演练前后源 SHA-256 均为 `65d4fb26305f51af21e78add4836e88a6a92e23fd61b93c14e9dc0fb90fa633a`（`SOURCE_UNCHANGED=True`）。
- 原始检查 JSON 存档：`target/release-1.5.2/{before,after,backup,rollback}.json`（工作区忽略目录）。

## 2. 发布准备核对

- 版本：`Cargo.toml` / `tauri.conf.json` / `Cargo.lock` 根包 `1.5.2`；`installer/version.4th` 保持 `0`；`setup.nsi` 回退值 `PRODUCT_VERSION="1.5.2"`、`PRODUCT_VERSION4="1.5.2.0"`、`PRODUCT_VERSION_FULL="1.5.2"`；`installer/check_versions.ps1` 通过。
- `scripts/test.ps1 -Smoke`（发布准备提交前）：`TEST_OK`/`SMOKE_OK`、`VERSION_INFO_OK 1.5.2`、`NO_HIDDEN_POWERSHELL_OK`、7 个安装器自检 OK、Rust 535 + helper 6 = 541 passed / 1 ignored；Node 10 套件 / 195 项。日志：`target/release-1.5.2/smoke-prep.log`。
- CHANGELOG：`[Unreleased]` 已转为 `## [1.5.2] - 2026-12-16` 面向用户的 Added/Changed/Fixed 与已知边界；未宣称 1.6.0。PLAN §0 记录 1.5.2 发布目标；§7.3 明确原 1.6.0 路线图未完成；§8 清单保持全部 `[ ]`；§13 新增前序版本欠账核对（上证50 研究卡未交付、§8 11 项未勾、历史 NOT_RUN 未清、P2/P3 未收口、recover 分支未评审、T4 待后续/T6 不排期）。

## 3. 历史 NOT_RUN 与欠账（未勾销，继续保留）

- 原 §6/§7.2 的 1.5.0「上证50 研究卡」未交付（1.5.0 实为投资内核 v2）；PLAN §8 对应项仍为 `[ ]`。
- §8 防遗忘清单 11 项全部 `[ ]`（2.0 研究 spike、1.4.0 罗盘回测报告、1.5.0 上证50 卡、1.6.0 条目、1.7.0、1.8.0、2.0.0、术语表、决策日志导出/复盘提醒、数据健康页在罗盘页可见、暂不做清单）。
- 历史验收 NOT_RUN：s7-s9（第二 Windows 用户/真实 NSIS/UAC/桌面壳/真实在线源等）；repair-batch（真实 UI 三入口点击等）；native-update-chain（真实 `/S` 与 `/UPDATEVIEW` 逐步证据、原位升级卸载、首次旧版转换具体证据、SmartScreen、降级演练）；render-boundary（真实 Tauri/WebView2、真实 OS IME、真实 `--serve` 交互、多标签页落盘）；研究数据增量（全量 300 股联机广度、真实用户库 v2→v3 迁移（本次仅隔离副本演练）、真实 16:10 任务等）。
- 数据层 2.0 §2 的 P2/P3 未正式收口验收；`recover/qoder-floating-ui` 分支仍未评审未合并；T4 待后续；T6 不排期。本轮不补做欠账。

## 4. 发布结果（2026-12-16 已完成）

### 4.1 发布准备提交与 CI

- 发布准备提交：`chore(release): prepare 1.5.2`，最终提交 `988561e612fcbe5cd24197f512f7129b2ad0ba96`（首次构建发现 `setup.nsi` 因编辑丢失 UTF-8 BOM 导致 NSIS `Bad text encoding`；恢复 BOM `EF BB BF` 并 amend 准备提交后重新验证；`check_versions.ps1` 通过）。
- `scripts/test.ps1 -Smoke`（准备提交前）：`TEST_OK`/`SMOKE_OK`、`VERSION_INFO_OK 1.5.2`、`NO_HIDDEN_POWERSHELL_OK`、7 个安装器自检 OK、Rust **535 + helper 6 = 541 passed / 1 ignored**；Node **10 套件 / 195 项**；日志 `target/release-1.5.2/smoke-prep.log`。
- push `origin/main`：`2adaeae..988561e`（含 13 个实现/文档提交 + 发布准备提交）；GitHub Actions CI run **`49804402120`**（head `988561e`）结论 **success**（job `test` 全部步骤通过）。

### 4.2 构建与核对

- 命令：`installer/build_release.ps1` → `RELEASE_OK`，`source_clean=True`、`archive_check=OK`（`ARCHIVE_CHECK=OK`）；构建日志 `target/release-1.5.2/build.log`。
- 产物：`dist/Shisui-Setup-1.5.2.exe` **27,482,675 B**，SHA-256 **`55c4ea0f2da34f1f61c196fd75208f5a50886ea7a3ac5d9961f3a0100537ea0e`**；`dist/build-manifest-1.5.2.json`（version 1.5.2、build_source_commit `988561e...`、source_clean true、setup_size 27482675、archive_check OK）。
- payload `Shisui.exe` SHA-256 **`fc84830f499ed5291314435a9c04bbb57f7a13ce5ea247a934f395852b7b24b4`**（FileVersion/ProductVersion `1.5.2`）；helper `shisui-setup-helper.exe` SHA-256 **`22240944fb6e6793f9df80e06b874d87f5514725c5d4a25105ef0a9127fc515b`**（`1.5.2`）。
- 7z 解包核对：安装包内 `Shisui.exe` 与 `$PLUGINSDIR\shisui-setup-helper.exe` 的 SHA-256 均与 manifest/payload 一致；安装包 `FileVersion=1.5.2.0`、`ProductVersion=1.5.2.0`；manifest 的 sha256/size/commit 均一致。
- 对 release exe 运行 `scripts/smoke_release.ps1 -ExePath src-tauri\target\release\shisui.exe`：退出码 0，`VERSION_INFO_OK 1.5.2`、`SMOKE_OK`（`SERVE_*_OK`、`COMPASS_*_OK` 等全部通过）；日志 `target/release-1.5.2/smoke-release.log`。

### 4.3 本地更新源发布与独立验签

- 构造隔离 `-DistDir target/release-1.5.2/publish-dist`，仅包含 `Shisui-Setup-1.5.2.exe`、`build-manifest-1.5.2.json`、`Shisui/` 目录；执行 `installer/publish_update.ps1 -ExpectedCommit 988561e612fcbe5cd24197f512f7129b2ad0ba96 -DistDir <隔离目录> -Notes <可读 UTF-8 中文说明>`（脚本协议接收原始 notes 文本，写入 latest.json 的 notes 为可读中文而非 base64）；输出 `published v1.5.2`、`PUBLISHED_COMMIT=988561e...`。
- 实际更新源 `%APPDATA%\ashare-quant\updates\latest.json`：version=`1.5.2`、file=`Shisui-Setup-1.5.2.exe`、sha256=`55c4...`、setup_size=`27482675`、build_source_commit=`988561e...`、notes 为可读中文更新说明；latest.json SHA-256 `5e255025e76d826b11d077505db49fef10e0ba4616df1065db13f590bbead40b`；更新目录内新安装包大小/哈希与构建产物一致（`HASH_MATCH True`、`SIZE_MATCH True`），保留既有旧版本包与 update 日志未删除。
- openssl 独立 Ed25519 验签：按 `shisui-update-v1\n{version}\n{file}\n{sha256}\n{notes}` 重建 UTF-8 payload（SHA-256 `11049140022feb9c285226459c8c0f8b1cfd48450e2be9d39379fea40d15f29b`），由 `src-tauri/update_signing_pub.hex` 构造 DER 公钥，使用 openssl 对 latest.json 中 64 字节签名验证：退出码 **0**，`Signature Verified Successfully`。验证日志 `target/release-1.5.2/verify-update.log`。

### 4.4 Tag、GitHub Release 与下载复核

- annotated tag `v1.5.2` 已创建并推送：标签对象 `88438c63501285008c109a78d61881497b6310f1` → 发布准备提交 `988561e612fcbe5cd24197f512f7129b2ad0ba96`。
- GitHub Release：`https://github.com/xiu-xinba/shisui/releases/tag/v1.5.2`，标题「拾穗 v1.5.2 · 沪深300 研究数据与 PIT 财报」，`draft=false`、`prerelease=false`，为当前最新发布（`--latest`）；正文包含变化（Added/Changed/Fixed）、升级提示（v3 自动迁移、`shisui.db.pre-v3.bak` 备份与回退、PIT 覆盖起点部分覆盖）、已知问题与边界（不宣称完整 1.6.0、前序欠账保持）、安装包大小/哈希/构建提交/payload/helper 哈希、compare `v1.5.1...v1.5.2`。
- 上传 asset：`Shisui-Setup-1.5.2.exe`，GitHub API asset `size=27482675`、`digest=sha256:55c4ea0f2da34f1f61c196fd75208f5a50886ea7a3ac5d9961f3a0100537ea0e`、state上传完成；`gh release download v1.5.2` 重新下载到 `target/release-1.5.2/downloaded/Shisui-Setup-1.5.2.exe` 并复算 SHA-256 = `55c4...`、大小 27,482,675 B，与本地构建和更新源一致。
- 发布记录提交：`docs(release): record v1.5.2 publication and CI results`（本文件与 PLAN §0/§13/README 更新），push 后文档提交 CI 结果在最终交付说明中给出。

### 4.5 发布后仍需注意

- 本轮不补做前序欠账（上证50 研究卡、§8 11 项、历史 NOT_RUN、数据层 P2/P3 收口、`recover/qoder-floating-ui` 分支评审、T4/T6）；原 1.6.0 路线图仍未完成。
- 请用户用 1.5.1 应用内更新到 1.5.2（原生更新链条正式升级），保留 `update.log` 与 `update_result.json` 供复核；不要替用户对真实数据目录执行迁移/演练（本次仅对只读副本执行，原库 SHA-256 未变）。

## 5. 用户实测补记（2026-12-16）

- 性质与来源：**用户实测 + 总部署对本机只读核对**（只读查询/读取，未修改任何文件；未由代理对真实数据目录执行迁移或安装）；用户反馈「从 1.5.1 桌面版应用内升级到 1.5.2 完成，使用暂未发现问题」。
- 注册表卸载项（只读）：`DisplayVersion=1.5.2.0`，`InstallLocation=E:\Shisui`。
- `%APPDATA%\ashare-quant\updates\update.log` 尾部（21:35）关键序列：

```text
update-agent started app_pid=26244 target=1.5.2
waiting for app pid=26244 to exit -> app process exited
staged installer ...\Shisui-Setup-e425c1ed0bdb51032a35a35557de8ed8.exe sha256=55c4ea0f2da34f1f61c196fd75208f5a50886ea7a3ac5d9961f3a0100537ea0e
starting installer [...] ["/UPDATEVIEW", "/D=E:\Shisui"]
installer exited code=Some(0)
installed FileVersion=1.5.2.0 target=1.5.2
runtime reported version=1.5.2 target=1.5.2
update verified; writing success result -> restarting app
```

- `updates\update_result.json`：`{"message":"更新完成，正在重启应用。","status":"success","version":"1.5.2"}`。
- 真实库 `%APPDATA%\ashare-quant\shisui.db`（只读 immutable 打开）：`integrity_check=ok`、`schema_migrations=[1,2,3]`；既有行数保持（`index_daily` 8098、`index_valuation` 535、`macro_series` 1725、`etf_daily_nav` 7232、`sync_watermark` 17；新研究表 0 行）；`shisui.db.pre-v3.bak` 存在、`integrity_check=ok`、max migration=2。
- 结论：**已覆盖（用户实测）**「1.5.1 原生 update-agent 全链应用内升级」「真实 /UPDATEVIEW 原位升级（1.5.1→1.5.2）」「真实用户库 v2→v3 自动迁移」三项；账本对应 C-16、C-23 状态更新为已覆盖。
- 边界（仍为 NOT_RUN / 未由此关闭）：
  - 仅单次实机升级，**无更新窗口逐步截图**；不是自动化更新 E2E 或多次/跨版本矩阵。
  - 仍不含 `/S` 静默安装/升级、卸载、失败回滚/真实降级演练、第二 Windows 用户/共享主机权限、DPI 缩放、非 UTC+8 机器日期语义；真实安装矩阵其余项（B-09、C-01 等）保持仍开放。
  - 上述真实库核对为只读；本补记不改真实数据目录，建议保留 `shisui.db.pre-v3.bak`、`update.log` 与 `update_result.json`。
