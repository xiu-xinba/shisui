# 1.5.7.4 四段小步修复、发布与安装验收（2026-12-25）

- **版本口径**：`1.5.7.4`（`Cargo/tauri = 1.5.7`、`installer/version.4th = 4`、PE `1.5.7.4`、Web `1.5.7-web`；四段小步：不打 tag、不建 GitHub Release）
- **基线**：`3ae1914`（1.5.7.3 发布记录）
- **UI 修复提交**：`050d299`（`fix(ui): unify sidebar date line`）
- **发布源码提交**：`1212e380b4f72f1e235bca42860f14593452595f`（`chore(release): prepare 1.5.7.4`，已推送 `origin/main`）

---

## 1. 变更内容

- **保留既有未提交修复**：进入本轮的 3 个改动文件 `src/index.html`、`src/layout.css`、`src/app.js` 经 `git diff` 审核与任务描述一致，原样保留并作为独立 fix 提交 `050d299`；未重写、未回退，未改动其他 UI 或业务逻辑。
- **展开侧栏**：`2026年12月24日 周四` 一行显示；年/月/日/周同为 `--sans`、`12px`、字重 `500`、`--label-2`，年月日按顺序连写，周几保留 6px 间距（`.rail-date-text` gap）。
- **折叠侧栏**：`12月24日` / `周四` 两行小字（10px），隐藏年份，不再出现 19px 大号日号；旧的 `.rail-date-main`/`.rail-date-day` 规则移除。
- **`setSideDate()`**：年月日同步输出「年/月/日」后缀，周几只保留「周X」；无效日期回退为「行情日期 / 未获取」。
- **文档/版本**：CHANGELOG 新增 `[1.5.7.4] - 2026-12-25`，说明侧栏日期统一排版与折叠态修复；`installer/version.4th` 4，`setup.nsi` PE 1.5.7.4；README 经检查无需修改，保持基线不变。

---

## 2. 门禁、CI 与构建

| 验证项 | 结果 | 关键证据 |
| --- | --- | --- |
| Node 语法与 228 项测试（修复提交前） | **PASS** | `node --check src/app.js` exit 0；`node --test tests/*.test.js` **228 passed / 0 failed** |
| 隔离本地门禁（`scripts/test.ps1 -Smoke`） | **PASS** | `VERSION_INFO_OK 1.5.7.4`、`clippy -D warnings` 0 警告、Rust `629 + 16 = 645 passed / 0 failed / 1 ignored`、Node 11 套件 `228 passed / 0 failed`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、`SERVE_WEB_PROCESS_TEST_OK`、`SMOKE_OK` / `TEST_OK` |
| GitHub Actions CI（`1212e38`） | **PASS** | Run [51753773213](https://github.com/xiu-xinba/shisui/actions/runs/51753773213)：`success` |
| 正式构建（`installer/build_release.ps1`） | **PASS** | `SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`RELEASE_OK`、`INSTALL_FILES=652`、`ARCHIVE_LICENSE_FILES=643`、`OCR_FILES=4` |
| Release 二进制冒烟（`scripts/smoke_release.ps1`） | **PASS** | `VERSION_INFO_OK 1.5.7.4`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK` |
| 网页版进程回归（`scripts/test_serve_web.ps1 -TestDesktopConflict`） | **PASS** | `LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2526`、RST/重启 `ELAPSED_MS=2560`、锁冲突网页 exit 1/桌面 exit 2、`SERVE_WEB_PROCESS_TEST_OK` |
| 真实 headless Edge 回归（`scripts/test_serve_web_edge.js`） | **PASS** | `EDGE_PAGE_LOADED=OK`、`TOKEN_META_CONSUMED=OK`、`SCRIPT_ORDER=OK`、`EDGE_LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2540`、`SERVE_WEB_EDGE_TEST_OK` |
| dist exe 内嵌前端断言（isolated APPDATA） | **PASS** | `EMBEDDED_HTML_HAS_RAIL_DATE_TEXT=OK MARKERS=rail-date-text,rail-date-date,rail-date-year,rail-date-week,side-date-day`；`EMBEDDED_CSS_DATE_STYLES_OK FONT_SANS=OK SIZE12_WEIGHT500_LABEL2=OK NO_19PX=OK`；折叠块为 10px、无旧 `.rail-date-main`/`.rail-date-day` |

### 产物指纹

| 产物 | 大小 / 版本 | SHA-256 |
| --- | --- | --- |
| `dist/Shisui-Setup-1.5.7.4.exe` | 27,836,727 B（FileVersion `1.5.7.4`） | `3948e2c3aede461e659d04b8185846b0adf573c9ad323842a8365ed88f55ecb4` |
| `dist/Shisui/Shisui.exe` / `E:\Shisui\Shisui.exe` | 25,801,728 B（FileVersion `1.5.7`，运行版本 `1.5.7.4`） | `86b9c8521bc47db294154c922f340ad5693ad77b968ebf19a1f8cdba6822821f` |
| `dist/Shisui/shisui-setup-helper.exe` / `E:\Shisui\shisui-setup-helper.exe` | — | `db2786877759844cd7f7fc52d2319911ea99c5843a8509bd93bdfbcc2032af20` |
| `dist/build-manifest-1.5.7.4.json` | `build_source_commit=1212e38...`、`source_clean=true`、`archive_check=OK` | — |
| `%APPDATA%\ashare-quant\updates\Shisui-Setup-1.5.7.4.exe` | 27,836,727 B | 与安装包一致 `3948e2c3...ecb4` |
| `%APPDATA%\ashare-quant\updates\latest.json` | `version=1.5.7.4`、`sig_len=128` | `f6a7b3a6b660398f839810192af104d63dbf20279b9efc5b2c995dca8c0f285e` |

---

## 3. 本地签名更新源与安装

- **发布更新源**：使用隔离暂存目录 `target/publish-dist-1.5.7.4`（仅放 1.5.7.4 安装包、manifest 与 payload）运行 `installer/publish_update.ps1 -ExpectedCommit 1212e380... -Notes "1.5.7.4：侧栏日期统一字体并改为常规年月日行"`，exit 0；`latest.json` version `1.5.7.4`、file `Shisui-Setup-1.5.7.4.exe`、sha256 `3948e2c3...ecb4`、setup_size 27,836,727、build_source_commit `1212e380b4f72f1e235bca42860f14593452595f`；更新包副本哈希与安装包一致。
- **独立验签**：从 `src-tauri/update_signing_pub.hex` 构造 DER 公钥，OpenSSL 对重算 payload 验签输出 **`Signature Verified Successfully`**（exit 0）。
- **安装前**：`SHISUI_PROCESSES=0`（无桌面版或 --serve-web 进程，未强杀任何用户进程）；真实库 `%APPDATA%\ashare-quant\shisui.db` 大小 4,124,672 B、mtime `2026-12-25 16:10:02`、SHA-256 `10c44297cd71948d38c0e4b36eaff2d93a1d1801ce5a490e1d73a960dedd8f65`。
- **安装**：`dist/Shisui-Setup-1.5.7.4.exe /S /D=E:\Shisui`，**安装器 exit 0**。
- **安装后核对**：
  - `E:\Shisui\Shisui.exe` 25,801,728 B，SHA-256 `86b9c852...821f`，与 `dist/Shisui/Shisui.exe` 完全一致；helper 哈希 `db2786...af20` 与构建一致；
  - 注册表 `DisplayVersion=1.5.7.4`；运行 `E:\Shisui\Shisui.exe --version-info` 输出 `1.5.7.4`（exit 0）；
  - `.serve.lock` 可独占打开（锁已释放）；安装后无残留 Shisui 进程；
  - **真实数据未改动**：`shisui.db` 大小 4,124,672 B、mtime `2026-12-25 16:10:02`、SHA-256 `10c44297...8f65`，安装前后逐项一致；
  - 已安装 exe 真实 headless Edge 回归：`EDGE_LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2555`、`SERVE_WEB_EDGE_TEST_OK`；快捷方式保持 `D:\Desktop\拾穗 · 网页版.lnk` → `E:\Shisui\Shisui.exe --serve-web`。

---

## 4. NOT_RUN 与使用提醒

- **真实浏览器人工视觉复核**：未在默认浏览器实际截图/目视检查展开态与折叠态；已用真实 headless Edge 验证页面加载与关闭自动退出，并断言 dist exe 内嵌 HTML/CSS 包含新日期结构、12px/500/--sans/--label-2 与折叠态 10px 规则。
- **应用内更新流**：未实测通过 `/UPDATEVIEW` 从 1.5.7.3 → 1.5.7.4 升级；已发布签名更新源并独立验签，安装采用 NSIS `/S` 原地安装。
- **其他未测**：真实 NSIS 卸载/回滚演练、隔离 VM/第二用户矩阵、正常桌面 GUI 全流程与原生 MessageBox 视觉；沿用 1.5.7.3 的 `serve-web` 协议边界（浏览器页面成功加载前被强杀/脚本完全不执行时不会建立 presence）。
- **使用提醒**：请关闭旧的浏览器页面后重新双击「拾穗 · 网页版」；如桌面版「拾穗」正在运行，先退出桌面版再打开网页版。
