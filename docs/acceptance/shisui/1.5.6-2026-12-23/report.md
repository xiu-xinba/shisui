# v1.5.6 正式发布验收报告（2026-12-23）

- **版本口径**：`1.5.6`（`installer/version.4th = 0`、PE `1.5.6.0`、Web `1.5.6-web`，1.5.x 小版本）
- **发布源码提交**：`9698f0dd178b71d1ffa2b29aba1a2ad01ee8451a`（`chore(release): prepare v1.5.6`）
- **Annotated Tag**：`v1.5.6`（`75ddca1656f6e852fd9048f57e6f98fb8ae4a93c`）
- **GitHub Release**：`https://github.com/xiu-xinba/shisui/releases/tag/v1.5.6`（`Latest`）

---

## 1. 本版交付内容

- **每日研判软件内直接查看 + 按需导出文件**（`144e72a`）：
  - **后端安全接口**：`core::report` 新增 `list_daily_reports`、`read_daily_report`、`export_daily_report_to`；严格校验 `YYYYMMDD` / `YYYY-MM-DD` 编号、拒绝路径穿越与符号链接/重解析点、2 MiB 读取上限，`commands::dispatch` 经 `spawn_blocking` 非阻塞执行；桌面端 `export_daily_report` 弹出系统原生「另存为」对话框并原子写入（拒绝 UNC/设备路径与符号链接目标）。
  - **前端软件内阅读器**：`src/research-model.js` 新增先全量转义 HTML 的安全 Markdown 渲染器 `renderDailyReportMarkdown`（支持标题、警告引用块、横向可滚动表格、列表、粗体与行内代码，杜绝 XSS）；「每日研判」页升级为软件内报告阅读器，支持自动加载最新报告、下拉切换历史日期、切换「排版阅读 / 原始 Markdown」、一键「复制全文」，点击「立即生成」后自动在软件内展开新报告；仅在用户点击「导出文件…」（桌面端另存为 / `--serve` 与网页端浏览器下载 `.md`）时输出外部文件。

---

## 2. 门禁、CI 与产物校验

| 验证项 | 结果 | 关键证据 |
| --- | --- | --- |
| 隔离本地门禁（`scripts/test.ps1 -Smoke`） | **PASS** | `VERSION_INFO_OK 1.5.6`、`clippy -D warnings` 0 警告、Rust `623 + 16 = 639 passed / 0 failed / 1 ignored`、Node 10 套件 `221 passed / 0 failed`（含 XSS 转义、T3 渲染边界与 `contract-sync` 17/17）、`SMOKE_OK` / `TEST_OK` |
| 隔离 `--serve` 探针 | **PASS** | `LIST_OK`、`READ_LATEST_OK`、`READ_BY_ID_OK`、`BAD_ID_REJECTED`（`../holdings.json` 拦截）、`SERVE_EXPORT_UNSUPPORTED` |
| GitHub Actions CI（`9698f0d`） | **PASS** | Run `51342647050`：`success`（10m7s，全部 29 步通过） |
| 正式构建（`installer/build_release.ps1`） | **PASS** | `SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`、`ARCHIVE_LICENSE_FILES=643`、`OCR_FILES=4`、`ECHARTS_VERSION=5.5.1` |
| Release 二进制隔离冒烟（`scripts/smoke_release.ps1`） | **PASS** | `VERSION_INFO_OK 1.5.6`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK` |
| 本地签名更新源（`installer/publish_update.ps1`） | **PASS** | `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `68f1d913c702190f99bf88c0bf046e8ea79cdd13b500255f2aaa0ca544222d61`），OpenSSL 独立 Ed25519 验签 **`Signature Verified Successfully`** |
| GitHub Release 回下校验 | **PASS** | `RELEASE_DOWNLOAD_VERIFIED_OK`（字节数与 SHA-256 与本地构建产物逐字节一致） |

### 产物指纹清单

| 产物 | 大小 / 版本 | SHA-256 |
| --- | --- | --- |
| `dist/Shisui-Setup-1.5.6.exe` | 27,726,815 B（FileVersion `1.5.6.0`） | `62dc373c8c4b08253f400c052bc1867bab0e7f04e2769b636e07f4e76e76bf72` |
| `dist/Shisui/Shisui.exe` | `1.5.6` / `1.5.6.0` | `5f0409bd637665484e40432671ec07a531bb7052a082d60d969d5732ec3e330f` |
| `dist/Shisui/shisui-setup-helper.exe` | `1.5.6` | `e32d13ae776d28ce2f43fd0e160f9497819f78f582bf94c29166934262e14dec` |
| `%APPDATA%\ashare-quant\updates\latest.json` | `version=1.5.6`, `sig_len=128` | `68f1d913c702190f99bf88c0bf046e8ea79cdd13b500255f2aaa0ca544222d61` |

---

## 3. NOT_RUN 声明

- 用户本机应用内 `1.5.5 → 1.5.6` `/UPDATEVIEW` 升级实测；
- 真实 Tauri/WebView2 桌面端点击「导出文件…」系统原生「另存为」对话框与排版阅读视觉实机复核；
- 隔离 VM 下 NSIS `/S` 静默安装与卸载矩阵实测。
