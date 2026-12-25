# 1.5.7.5 四段小步修复、字体重设、发布与安装验收（2026-12-25）

- **版本口径**：`1.5.7.5`（`Cargo/tauri = 1.5.7`、`installer/version.4th = 5`、PE `1.5.7.5`、Web `1.5.7-web`；四段小步：不打 tag、不建 GitHub Release）
- **基线**：`3a4efe0`（1.5.7.4 发布记录）
- **修复与字体重设提交**：`a100eab`（`fix(serve,ui): harden desktop lock order, multi-tab presence and redesign typography`）
- **发布源码提交**：`4663311d4966946134875bd560628d96c847c4fe`（`chore(release): prepare 1.5.7.5`，已推送 `origin/main`）

---

## 1. 变更内容

- **桌面单写者锁前置（`src-tauri/src/main.rs`）**：将 `.serve.lock` 获取改由独立插件 `desktop_data_dir_lock_plugin()` 紧跟 `tauri_plugin_single_instance` 注册，确保严格在单实例检查通过之后、窗口/WebView2 与 `.setup()` 之前执行；修复网页版占锁时桌面版冲突退出前提前执行 DB 播种、预览清理、建窗闪现与托盘创建的问题。
- **网页版多标签 HTTP/1.1 连接池防耗尽（`src/serve-presence.js`、`tests/serve-presence.test.js`）**：启动时立即提取字符串 `serveToken` 副本（不持有 DOM 节点），同步抢占首条 SSE 连接并结合 Web Locks（`ifAvailable` 探测 + leader 接管）协调同浏览器配置多标签稳态仅占 1 条 SSE 流（避免 6+ 标签页占满 HTTP/1.1 同源 6 连接上限导致 `/api/invoke` 卡死）；新增 2 项 Node 测试（8/8 通过）。
- **测试脚本与文档收口（`scripts/test_serve_web.ps1`、`DESIGN.md`、历史验收报告）**：`-TestDesktopConflict` 预埋 4 个 `ocr_preview` 探针断言 `.setup()` 未运行（`PRE_SETUP_ISOLATED=OK`），并在 `finally` 自动清理临时 `target/serve-web-test-*` 目录；同步 `DESIGN.md` 的字体体系、侧栏日期、设置导航 `252px` 及研判 5 页签；对 1.5.7.2/1.5.7.3/serve-web 报告中的本机路径做脱敏。
- **全局四角色字体体系重设（`src/styles.css`、`src/layout.css`、`src/research.css`、`src/quota.css`、`src/app.js`）**：
  - 标题与标的衬线（`--serif`）：优先 `Source Han Serif SC` / `Noto Serif SC`（思源宋体可变字体，淘汰点阵 `SimSun` 与伪粗体 `STSong`），中文标题采用正微字距与深/浅光学字重（`600` / `650`，品牌「拾穗」`700`）；
  - 正文与界面无衬线（`--sans`）：优先 `Noto Sans SC`（思源黑体可变字体）与 `Segoe UI Variable Text`，按深/浅主题微调光晕字距；保留 1.5.7.4 侧栏日期 `12px / 500 / --sans` 契约；
  - 金融数值（`--num`）：`Segoe UI Variable Display / Text` + `tabular-nums lining-nums`；
  - 代码/路径/日志（`--mono`）：统一收敛至 `Cascadia Mono / Consolas`；ECharts 图表令牌同步对齐。

---

## 2. 门禁、CI 与构建

| 验证项 | 结果 | 关键证据 |
| --- | --- | --- |
| 隔离本地门禁（`scripts/test.ps1 -Smoke`） | **PASS** | `VERSION_INFO_OK 1.5.7.5`、`clippy -D warnings` 0 警告、Rust `630 + 16`（0 failed / 1 ignored）、Node 11 套件（含 `serve-presence.test.js` 8/8、`contract-sync.test.js` 17/17）、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、`PRE_SETUP_ISOLATED=OK`、`SERVE_WEB_PROCESS_TEST_OK`、`SMOKE_OK` / `TEST_OK` |
| GitHub Actions CI（`4663311`） | **PASS** | Run [51762288794](https://github.com/xiu-xinba/shisui/actions/runs/51762288794)：`success`（8m6s） |
| 正式构建（`installer/build_release.ps1`） | **PASS** | `SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`RELEASE_OK`、`INSTALL_FILES=652`、`ARCHIVE_LICENSE_FILES=643`、`OCR_FILES=4` |
| Release 二进制冒烟（`scripts/smoke_release.ps1`） | **PASS** | `VERSION_INFO_OK 1.5.7.5`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK` |
| Release 网页版进程回归（`scripts/test_serve_web.ps1 -TestDesktopConflict`） | **PASS** | `LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2523`、RST/重启 `ELAPSED_MS=2549`、`LOCK_CONFLICT_DESKTOP_EXIT2_OK PRE_SETUP_ISOLATED=OK`、`SERVE_WEB_PROCESS_TEST_OK` |
| Release 真实 headless Edge 回归（`scripts/test_serve_web_edge.js`） | **PASS** | `EDGE_PAGE_LOADED=OK`、`TOKEN_META_CONSUMED=OK`、`SCRIPT_ORDER=OK`、`EDGE_LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2540`、`SERVE_WEB_EDGE_TEST_OK`（另在 debug 产物连续 3 轮均 2533–2581ms exit 0） |
| 深/浅双主题与折叠侧栏真机渲染复核 | **PASS** | 无头 Edge `1280×820` 实拍深/浅总览、持仓、全屏设置与折叠侧栏，确认 `Noto Serif SC` / `Noto Sans SC` / `Segoe UI Variable` 生效且层次清晰 |

### 产物指纹

| 产物 | 大小 / 版本 | SHA-256 |
| --- | --- | --- |
| `dist/Shisui-Setup-1.5.7.5.exe` | 27,798,299 B（FileVersion `1.5.7.5`） | `28c3b991d55263fa012f1413f42c9fd59d95dfb9bf10939cc9fd3c24945f0091` |
| `dist/Shisui/Shisui.exe` / `E:\Shisui\Shisui.exe` | 25,791,488 B（FileVersion `1.5.7`，运行版本 `1.5.7.5`） | `c6aa3fa12ac4df233b9926e4ac1edba699ceff1cd95d85ad7d21b533f94b9101` |
| `dist/Shisui/shisui-setup-helper.exe` / `E:\Shisui\shisui-setup-helper.exe` | — | `9622bafc459cf95c1dc08fe0d5067e9b2b7a75ae8bbaef8ae5fb34e26fbbd3f6` |
| `dist/build-manifest-1.5.7.5.json` | `build_source_commit=4663311...`、`source_clean=true`、`archive_check=OK` | — |
| `%APPDATA%\ashare-quant\updates\Shisui-Setup-1.5.7.5.exe` | 27,798,299 B | 与安装包一致 `28c3b991...0091` |
| `%APPDATA%\ashare-quant\updates\latest.json` | `version=1.5.7.5`、`signature_len=128` | `7e7d31736219666a7c9aa40e41d24bda76b5931403aea195a3e251bd3260bf37` |

---

## 3. 本地签名更新源与安装

- **发布更新源**：使用隔离暂存目录 `target/publish-dist-1.5.7.5` 运行 `installer/publish_update.ps1 -ExpectedCommit 4663311d4966946134875bd560628d96c847c4fe`，输出 `published v1.5.7.5 -> %APPDATA%\ashare-quant\updates`；更新包副本 SHA-256 与安装包一致。
- **独立验签**：使用 `src-tauri/update_signing_pub.hex` 构造 DER 公钥，OpenSSL 对重算 payload 验签输出 **`Signature Verified Successfully`**（exit 0）。
- **安装前**：`SHISUI_PROCESSES=0`；真实库 `%APPDATA%\ashare-quant\shisui.db` 大小 4,124,672 B、mtime `2026-12-25 16:54:18`、SHA-256 `c1a87c184ba26f1ec36c230b2ab3fb73c99779f5e190d63285a09fc54309cb12`。
- **安装**：`dist/Shisui-Setup-1.5.7.5.exe /S /D=E:\Shisui`，**NSIS exit 0**。
- **安装后核对**：
  - `E:\Shisui\Shisui.exe` 25,791,488 B，SHA-256 `c6aa3fa1...9101` 与构建 payload 完全一致；helper 哈希 `9622bafc...d3f6` 与构建一致；
  - 注册表 `DisplayVersion=1.5.7.5`、`InstallLocation=E:\Shisui`；`E:\Shisui\Shisui.exe --version-info` 输出 `1.5.7.5`（exit 0）；
  - `.serve.lock` 可独占打开（`LOCK_FREE=OK`）；无残留 Shisui 进程；
  - **真实数据未改动**：`shisui.db` 大小 4,124,672 B、mtime `2026-12-25 16:54:18`、SHA-256 `c1a87c18...cb12`，安装前后逐项一致；
  - 已安装 exe 真实 headless Edge 回归：`EDGE_LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2580`、`SERVE_WEB_EDGE_TEST_OK`。

---

## 4. NOT_RUN 边界

- 未执行真实桌面 GUI 人工交互全流程、应用内 `/UPDATEVIEW` 自升级、NSIS 卸载/回滚/隔离 VM 矩阵与原生 MessageBox 视觉点检；`--serve-web` 仍保持无「首次连接超时」的既有协议边界。
