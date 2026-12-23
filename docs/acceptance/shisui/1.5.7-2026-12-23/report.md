# v1.5.7 正式发布验收报告（2026-12-23）

- **版本口径**：`1.5.7`（`installer/version.4th = 0`、PE `1.5.7.0`、Web `1.5.7-web`，1.5.x 小版本）
- **发布源码提交**：`fc20f9af5cd17a620ae74317683931f7bda4796f`（`chore(release): prepare v1.5.7`）
- **Annotated Tag**：`v1.5.7`（`5e184df1620a3ab055d3580a02537bf08d31e690`）
- **GitHub Release**：`https://github.com/xiu-xinba/shisui/releases/tag/v1.5.7`（`Latest`）

---

## 1. 本版交付内容

1. **设置页分类与侧栏导航重构**（`c17390a`）：
   - 以 `LM.SETTINGS_NAV_GROUPS` 作为单一事实源，将原先含单条孤立组（含「关于 → 关于」重复命名）的四分组重整为 **3 组 × 2 项**均衡结构：
     - **偏好与行为**：外观与显示（主题、界面密度、动效）、启动与托盘（关闭行为、开机托盘）；
     - **服务与数据**：AI 模型与额度（接口档案、模型、额度）、数据与本地库（缓存、Pack、数据健康）；
     - **帮助与系统**：快捷键与术语（快捷键速查、指标术语表）、更新与关于（版本、签名更新、诊断）。
   - 为六个分区补齐专属 SVG 图标（新增 `#i-book`）、单行功能简述、分组分隔线、「有更新」侧栏徽标提示、252px 侧栏宽与窄屏紧凑横排适配，同步对齐六个面板页头标题及 `UX-CONTRACT.md` / `DESIGN.md`。
   - 修复「更新与关于」面板点击「打开数据目录」出错时的未定义状态变量引用。
2. **整合 `1.5.6.1` 软件内每日研判简报式排版升级**（`07334e4`）：题头卡、章节目录快速跳转条、分节卡片、双列市场快照键值网格、表格状态徽标/盈亏配色/原因码胶囊、嵌套二级列表与深浅色主题令牌统一。

---

## 2. 门禁、CI 与产物校验

| 验证项 | 结果 | 关键证据 |
| --- | --- | --- |
| 隔离本地门禁（`scripts/test.ps1 -Smoke`） | **PASS** | `VERSION_INFO_OK 1.5.7`、`clippy -D warnings` 0 警告、Rust `623 + 16 = 639 passed / 0 failed / 1 ignored`、Node 10 套件 `222 passed / 0 failed`（含 `layout-model.test.js` 11/11 分组均衡性断言）、`SMOKE_OK` / `TEST_OK` |
| GitHub Actions CI（`fc20f9a`） | **PASS** | Run `51358693798`：`success`（6m44s，全部 29 步通过） |
| 正式构建（`installer/build_release.ps1`） | **PASS** | `SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`、`ARCHIVE_LICENSE_FILES=643`、`OCR_FILES=4`、`ECHARTS_VERSION=5.5.1` |
| Release 二进制隔离冒烟（`scripts/smoke_release.ps1`） | **PASS** | `VERSION_INFO_OK 1.5.7`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK` |
| 本地签名更新源（`installer/publish_update.ps1`） | **PASS** | `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `a20cf08a6d3705a0c65ed62d345d87ca614302f244b3a0aea1751fb763aafbbf`），OpenSSL 独立 Ed25519 验签 **`Signature Verified Successfully`** |
| GitHub Release 回下校验 | **PASS** | `RELEASE_DOWNLOAD_VERIFIED_OK`（字节数与 SHA-256 与本地构建产物逐字节一致） |

### 产物指纹清单

| 产物 | 大小 / 版本 | SHA-256 |
| --- | --- | --- |
| `dist/Shisui-Setup-1.5.7.exe` | 27,722,957 B（FileVersion `1.5.7.0`） | `e22f961553e4bde3b49992536796bb3ffc00a676afc7c3f0142b62cd0d8eeab9` |
| `dist/Shisui/Shisui.exe` | `1.5.7` / `1.5.7.0` | `556bc14c15347f80e805ac883ef9d3ca955566ccbc81dba73efad849e86a56c6` |
| `dist/Shisui/shisui-setup-helper.exe` | `1.5.7` | `69bc752e93d75ae41a710632087f5a20580b8add8a019937acb806662407509e` |
| `%APPDATA%\ashare-quant\updates\latest.json` | `version=1.5.7`, `sig_len=128` | `a20cf08a6d3705a0c65ed62d345d87ca614302f244b3a0aea1751fb763aafbbf` |

---

## 3. NOT_RUN 声明

- 用户本机应用内 `1.5.6.1 → 1.5.7` `/UPDATEVIEW` 升级与设置侧栏深浅色视觉实机复核；
- 隔离 VM 下 NSIS `/S` 静默安装与卸载矩阵实测。
