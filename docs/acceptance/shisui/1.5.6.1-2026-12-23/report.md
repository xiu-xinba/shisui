# 1.5.6.1 四段小步发布验收报告（2026-12-23）

- **版本口径**：`1.5.6.1`（`Cargo = 1.5.6`、`installer/version.4th = 1`、PE `1.5.6.1`、Web `1.5.6-web`；四段修订不打 Git tag / 不建 GitHub Release，直推本地签名更新源）
- **发布源码提交**：`2585e848ed88845c1d4b0c15012b7d996bc4d7fe`（`chore(release): prepare 1.5.6.1`）

---

## 1. 本版交付内容

- **软件内每日研判报告排版升级**（`07334e4`）：
  - 修复阅读器中未定义 CSS 变量（`--border`/`--accent`/`--accent-soft`/`--mono`），统一使用 `styles.css` 深浅色「市场通书」令牌；
  - 升级 `renderDailyReportMarkdown` 为编辑部简报排版：新增题头卡（`.report-md-hero`）、多章节自动目录跳转条（`.report-md-toc`）、分节卡片（`.report-md-section`）、2 列市场快照键值网格（`.report-md-kv`）、多列表格数值右对齐/语义状态徽标/技术语气与盈亏红绿配色/原因码等宽标签，以及缩进二级嵌套列表支持；全量先转义 HTML 保持零 XSS，导出 `.md` 原文保持不变。

---

## 2. 门禁、CI 与产物校验

| 验证项 | 结果 | 关键证据 |
| --- | --- | --- |
| 隔离本地门禁（`scripts/test.ps1 -Smoke`） | **PASS** | `VERSION_INFO_OK 1.5.6.1`、`clippy -D warnings` 0 警告、Rust `623 + 16 = 639 passed / 0 failed / 1 ignored`、Node 10 套件 `221 passed / 0 failed`、`SMOKE_OK` / `TEST_OK` |
| GitHub Actions CI（`2585e84`） | **PASS** | Run `51353113041`：`success`（5m50s，全部 29 步通过） |
| 正式构建（`installer/build_release.ps1`） | **PASS** | `SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`、`ARCHIVE_LICENSE_FILES=643`、`OCR_FILES=4` |
| Release 二进制隔离冒烟（`scripts/smoke_release.ps1`） | **PASS** | `VERSION_INFO_OK 1.5.6.1`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK` |
| 本地签名更新源（`installer/publish_update.ps1`） | **PASS** | `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `fc525b433a2bb1bd49e8f21acdb254822b66c0c17edfe21f276aa2393fb1236c`），OpenSSL 独立 Ed25519 验签 **`Signature Verified Successfully`** |

### 产物指纹清单

| 产物 | 大小 / 版本 | SHA-256 |
| --- | --- | --- |
| `dist/Shisui-Setup-1.5.6.1.exe` | 27,727,450 B（FileVersion `1.5.6.1`） | `de0ac166ff711de1fa0e1324b083f85369a4bd6a1a5a18db57ad6878b675f8b3` |
| `dist/Shisui/Shisui.exe` | `1.5.6` / `1.5.6.0` | `940800eaa822f70a5af622691a617a68f64f496771d0a7242fcf430fea660d4d` |
| `dist/Shisui/shisui-setup-helper.exe` | `1.5.6` | `b418f66ac83d8ff85a516b793cdb7393f41260126b6571834a3602028d8cc885` |
| `%APPDATA%\ashare-quant\updates\latest.json` | `version=1.5.6.1`, `sig_len=128` | `fc525b433a2bb1bd49e8f21acdb254822b66c0c17edfe21f276aa2393fb1236c` |

---

## 3. NOT_RUN 声明

- 用户本机应用内 `1.5.6 → 1.5.6.1` `/UPDATEVIEW` 升级与软件内排版视觉实机复核；
- 隔离 VM 下 NSIS `/S` 静默安装与卸载矩阵实测。
