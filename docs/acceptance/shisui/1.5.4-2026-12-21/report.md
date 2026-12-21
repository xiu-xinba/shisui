# 拾穗 v1.5.4 正式发布验收记录（2026-12-21）

- 发布版本：`1.5.4`（`installer/version.4th = 0`、PE/安装器四段 `1.5.4.0`、Web 运行时 `1.5.4-web`）
- 定位：1.5.x 小版本更新，**不占用、也不宣称完成 1.6.0 完整路线图**（`docs/PLAN.md` §8 1.6.0 保持 `[ ]`）
- 源码提交：`28cce28cfd504584334d190aa1b3e01724cf4b12`（`SOURCE_CLEAN = True`）
- Annotated Tag：`v1.5.4`（tag object SHA `b1832d4040616f3f12afd2f51c6e024dff9f536f`）
- GitHub Release：`https://github.com/xiu-xinba/shisui/releases/tag/v1.5.4`（`Latest`）

---

## 1. 本次收录范围（相对 `v1.5.3`）

1. **全面审查 P3 全部 7 项清零（47/47）**：见 [audit-p3-2026-12-21/report.md](../audit-p3-2026-12-21/report.md)（`88134ae`..`2cb728b`）。
2. **持仓导入重复证券代码阻断（`B-17`）+ 六项指标只读术语表（`A-04`）+ 历史分支归档（`D-01`）**：见 [b17-glossary-2026-12-21/report.md](../b17-glossary-2026-12-21/report.md)（`ef6fe28`、`6361c74`）。
3. **批次 2 收口与隔离补测（`A-16` / `A-06` / `B-38` / `B-04` / `C-10` / `C-13`）**：见 [batch2-remediation-2026-12-21/report.md](../batch2-remediation-2026-12-21/report.md)（`8f2ec40`..`a0cefe8`）。
4. **路线 A（`A-02` 2.0 研究 Spike 定稿 + `A-03` 1.4.0 真实 6 指数样本外诊断报告）**：见 [`docs/rules/research-spike-2.0.md`](../../../rules/research-spike-2.0.md) 与 [compass-walkforward-2026-12-21/report.md](../compass-walkforward-2026-12-21/report.md)（`1ba75d3`、`6f3d2cb`，修复 `000016` CSIndex PE 预热与来源归属，全部 6 指数 `conclusion_allowed = false`）。
5. **路线 B（1.6.0 数据层本机收口：`A-13` / `A-14` / `A-17` 关闭 + `A-20` 统一 PIT 契约与审计）**：见 [data-layer-160-2026-12-21/report.md](../data-layer-160-2026-12-21/report.md)（`20ae1f2`..`6052307`），另于 `8cae566` 消除 C-10 loopback mock 的 Windows TCP RST 竞态，于 `28cce28` 适配 GUI 子系统 Release exe 的 `--sync-incremental --dry-run` 冒烟探针。

---

## 2. 发布前门禁与远端 CI 证据

- **本地隔离 `$env:APPDATA` 全量门禁**（`scripts/test.ps1 -Smoke`）：
  - `check_versions.ps1`：`1.5.4` / `1.5.4.0` / `1.5.4-web` 全部一致
  - `CARGO_PROFILE_GUARDS_OK`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、7 项安装器自检 + `PATH_GUARD_OK`
  - `cargo clippy --offline --locked --all-targets -- -D warnings`：0 警告
  - Rust 单测：`shisui` **612 passed / 0 failed / 1 ignored** + `shisui-setup-helper` **16 passed / 0 failed**（合计 **628 passed**）
  - Node 前端测试：11 项 `node --check` + 10 套件合计 **217 passed / 0 failed**
  - Debug 冒烟：`VERSION_INFO_OK 1.5.4`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK`、`TEST_OK`
- **GitHub Actions 远端 CI**：
  - `938d2aa`（`chore(release): prepare v1.5.4`）：run `50814874686` **`success`**（10m11s）
  - `28cce28`（最终 tag 提交）：run `50846506751` **`success`**（7m55s，全部 29 步通过）

---

## 3. 正式构建产物、签名更新源与回下校验

- **正式安装包构建**（`installer/build_release.ps1`，`BUILD_SOURCE_COMMIT = 28cce28cfd504584334d190aa1b3e01724cf4b12`，`SOURCE_CLEAN = True`）：
  - `Shisui.exe` SHA-256：`24a0993e46fe89f191a0220a588fdf16e50a027f7a28dc4b8ffeddfb102e00e7`（`FileVersion = 1.5.4.0`）
  - `shisui-setup-helper.exe` SHA-256：`6a8fd9342f3f2387595dfb160c6ae35d46d91e8b1d7d6b2acdb1a3310584bb9c`
  - `dist/Shisui-Setup-1.5.4.exe`：大小 **27,657,243 bytes**，SHA-256 **`331701687b93dd3785dcc0a8c819a957afab6d8e64e3bb9370cfe63c2d830bc0`**
  - 归档校验：`ARCHIVE_CHECK = OK`，随包许可证文件 `643`（shipped crates `355` / copied `346` / declared_only `9` / build_only `21`），`ECharts 5.5.1`（`e84270bd...`）
  - Release 二进制隔离冒烟（`scripts/smoke_release.ps1`）：`VERSION_INFO_OK 1.5.4`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK`
- **本机签名更新源**（`installer/publish_update.ps1 -ExpectedCommit 28cce28...`）：
  - 目标目录：`%APPDATA%\ashare-quant\updates`（不触碰用户持仓/设置/数据库）
  - `latest.json` SHA-256：`58f0f7c41983c760cf71fab2aa1e2003b774e3bcf3509af72746c9ec038217ff`
  - 独立 OpenSSL Ed25519 验签（对照内置公钥 `src-tauri/update_signing_pub.hex`）：**`Signature Verified Successfully`**
- **GitHub Release 回下校验**：
  - 下载 `https://github.com/xiu-xinba/shisui/releases/tag/v1.5.4` 中的 `Shisui-Setup-1.5.4.exe` 复算：`RELEASE_DOWNLOAD_VERIFIED_OK size=27657243 sha256=331701687b93dd3785dcc0a8c819a957afab6d8e64e3bb9370cfe63c2d830bc0`。

---

## 4. NOT_RUN（诚实记录）

- 用户本机应用内 `1.5.3 → 1.5.4` `/UPDATEVIEW` 实际点击升级（待你在客户端「设置 → 关于 → 检查更新」实测）。
- 真实 Tauri/WebView2 GUI 视觉复核（术语表、复盘提醒、完整数据健康页折叠区）与隔离 VM `/S` 卸载/回滚矩阵。
