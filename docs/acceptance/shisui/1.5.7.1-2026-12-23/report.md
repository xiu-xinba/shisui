# 1.5.7.1 四段小步发布验收报告（2026-12-23）

- **版本口径**：`1.5.7.1`（`Cargo = 1.5.7`、`installer/version.4th = 1`、PE `1.5.7.1`、Web `1.5.7-web`；四段修订不打 Git tag / 不建 GitHub Release，直推本地签名更新源）
- **发布源码提交**：`c243eb62534ec6ddccb3c14eda37236c290ce95c`（`chore(release): prepare 1.5.7.1`）

---

## 1. 本版交付内容

- **设置页全屏展示与导航去图标**（`3e25435`）：
  - `#app[data-page="settings"]` 隐藏主侧栏 `#sidebar` 并占满单列全屏（避免主侧栏与设置导航双侧栏并排拥挤），强化「返回工作台」按钮可见性；
  - 移除设置导航六项的图标占位，保留清爽纯文字标题 + 单行功能简述，同步更新 `LM.SETTINGS_NAV_GROUPS`、`tests/layout-model.test.js`、`UX-CONTRACT.md` 与 `DESIGN.md`。

---

## 2. 门禁、CI 与产物校验

| 验证项 | 结果 | 关键证据 |
| --- | --- | --- |
| 隔离本地门禁（`scripts/test.ps1 -Smoke`） | **PASS** | `VERSION_INFO_OK 1.5.7.1`、`clippy -D warnings` 0 警告、Rust `623 + 16 = 639 passed / 0 failed / 1 ignored`、Node 10 套件 `222 passed / 0 failed`、`SMOKE_OK` / `TEST_OK` |
| GitHub Actions CI（`c243eb6`） | **PASS** | Run `51365264802`：`success`（10m17s，全部 29 步通过） |
| 正式构建（`installer/build_release.ps1`） | **PASS** | `SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`、`ARCHIVE_LICENSE_FILES=643`、`OCR_FILES=4` |
| Release 二进制隔离冒烟（`scripts/smoke_release.ps1`） | **PASS** | `VERSION_INFO_OK 1.5.7.1`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK` |
| 本地签名更新源（`installer/publish_update.ps1`） | **PASS** | `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `fd9c6dbda0947170f5f4e1535141f6e154322cfd1bd61b99580fcb84f2a7e2c6`），OpenSSL 独立 Ed25519 验签 **`Signature Verified Successfully`** |

### 产物指纹清单

| 产物 | 大小 / 版本 | SHA-256 |
| --- | --- | --- |
| `dist/Shisui-Setup-1.5.7.1.exe` | 27,724,177 B（FileVersion `1.5.7.1`） | `56143375cdfa2791b39cc2576a18e20e191d0e6425824e60ddceaf3c6c6e5b80` |
| `dist/Shisui/Shisui.exe` | `1.5.7` / `1.5.7.0` | `3c46c52b189cef124223963e4aeebe50136915e9133e94cdfd0e0450d6fac797` |
| `dist/Shisui/shisui-setup-helper.exe` | `1.5.7` | `9285dce8545e656f22161f6106960c26040af4c713df73523f4cc12972f5d5aa` |
| `%APPDATA%\ashare-quant\updates\latest.json` | `version=1.5.7.1`, `sig_len=128` | `fd9c6dbda0947170f5f4e1535141f6e154322cfd1bd61b99580fcb84f2a7e2c6` |

---

## 3. NOT_RUN 声明

- 用户本机应用内 `1.5.7 → 1.5.7.1` `/UPDATEVIEW` 升级与全屏设置页视觉实机复核；
- 隔离 VM 下 NSIS `/S` 静默安装与卸载矩阵实测。
