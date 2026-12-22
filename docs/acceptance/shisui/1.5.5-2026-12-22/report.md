# v1.5.5 正式发布验收报告（2026-12-22）

- **版本口径**：`1.5.5`（`installer/version.4th = 0`、PE `1.5.5.0`、Web `1.5.5-web`，1.5.x 小版本，不占用 `1.7.0` 正式发布号）
- **发布源码提交**：`69e4dce1df33683562ad547ff4e58924c54d1a18`（`chore(release): prepare v1.5.5`）
- **Annotated Tag**：`v1.5.5`（`a04e3cd6e3aa30661791a1aae61ea9bbed5f571b`）
- **GitHub Release**：`https://github.com/xiu-xinba/shisui/releases/tag/v1.5.5`（`Latest`）

---

## 1. 本版交付内容

1. **1.7.0 海外观察域前置 Spike 与最小只读实现**（`6230743` / `bfd7487` / `afb7487`）：
   - 规格与验收：[overseas-domain-1.7.0.md](../../../rules/overseas-domain-1.7.0.md)、[overseas-170-2026-12-22](../../shisui/overseas-170-2026-12-22/report.md)。
   - `core::overseas`（Schema `shisui-overseas/1`）：U.S. Treasury 官方 par/real yield（10Y/2Y/2s10s/10Y TIPS 及同日隐含盈亏平衡通胀）、CFETS 官方 `USD/CNY` 中间价（降级 `133.USDCNH` 显式标 `offshore_spot_fallback`）、标普500（`100.SPX`）与纳斯达克100（`100.NDX100`）日线与 MA200、国内 QDII ETF（`513500` / `513100` / `159941`）同日同币种（CNY）折溢价核验（滞后诚实标 `stale / NAV_LAGS_CLOSE`）、显式重叠提示（`overlap_warning`），以及官方估值未获许可闸门（`missing / OVERSEAS_INDEX_VALUATION_UNLICENSED`）。
   - `source_registry` / `pit` 同步登记 `UsTreasury` / `FxUsdCny` / `OverseasIndex`、`us_treasury` / `cfets` 及逐项 PIT 状态；`commands::get_overseas_research` 经 `tokio::task::spawn_blocking` 隔离调用并完成 `generate_handler!` 闭环。
   - 研判页新增独立「海外观察」只读子页签与演示适配（遵守 T3 渲染边界，零交易指令）。
2. **NYSE Rule 7.2 美股交易日历与滞后守卫**（`4783198` / `d736e17`）：
   - 新增 `core::us_calendar`（`nyse_rule_7_2_builtin`），覆盖 NYSE 常规 10 个年度法定休市日（含周六元旦不向 12-31 调休特例、历史全国哀悼日与 13:00 ET 提前收盘日）及美国联邦夏令时（EST/EDT），计算目标美东交易日与跳休市滞后统计，驱动美股指数（滞后 ≥2 日 `OVERSEAS_INDEX_STALE`）与美债曲线（滞后 ≥3 日 `US_TREASURY_STALE`）诚实降级。

---

## 2. 门禁、CI 与产物校验

| 验证项 | 结果 | 关键证据 |
| --- | --- | --- |
| 隔离本地门禁（`scripts/test.ps1 -Smoke`） | **PASS** | `VERSION_INFO_OK 1.5.5`、`clippy -D warnings` 0 警告、Rust `622 + 16 = 638 passed / 0 failed / 1 ignored`、Node 10 套件 `219 passed / 0 failed`、`SMOKE_OK` / `TEST_OK` |
| GitHub Actions CI（`69e4dce`） | **PASS** | Run `50907910019`：`success`（7m54s，全部 29 步通过） |
| 正式构建（`installer/build_release.ps1`） | **PASS** | `SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`、`ARCHIVE_LICENSE_FILES=643`、`OCR_FILES=4`、`ECHARTS_VERSION=5.5.1` |
| Release 二进制隔离冒烟（`scripts/smoke_release.ps1`） | **PASS** | `VERSION_INFO_OK 1.5.5`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK` |
| 本地签名更新源（`installer/publish_update.ps1`） | **PASS** | `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `80a45ed13f93213c9cdac8d0468a8e4a5db6beff6481ea8199f832bf8f0f4164`），OpenSSL 独立 Ed25519 验签 **`Signature Verified Successfully`** |
| GitHub Release 回下校验 | **PASS** | `RELEASE_DOWNLOAD_VERIFIED_OK`（字节数与 SHA-256 与本地构建产物逐字节一致） |

### 产物指纹清单

| 产物 | 大小 / 版本 | SHA-256 |
| --- | --- | --- |
| `dist/Shisui-Setup-1.5.5.exe` | 27,703,772 B（FileVersion `1.5.5.0`） | `86677f2c175ace110d78f9d2bc4337d8ab2761a7b1e331da02cc5ab12036d6ac` |
| `dist/Shisui/Shisui.exe` | `1.5.5` / `1.5.5.0` | `c6ffc103a6e49abc7628eed22302a16a92622b11b42512d8a4797b4a38435943` |
| `dist/Shisui/shisui-setup-helper.exe` | `1.5.5` | `12a9d1eea3ce08019f4eac7b27ebd17a6b89a1e066ad6348423a01a7d27e1ed4` |
| `%APPDATA%\ashare-quant\updates\latest.json` | `version=1.5.5`, `sig_len=128` | `80a45ed13f93213c9cdac8d0468a8e4a5db6beff6481ea8199f832bf8f0f4164` |

---

## 3. NOT_RUN 声明

- 用户本机应用内 `1.5.4 → 1.5.5` `/UPDATEVIEW` 升级实测；
- 真实 Tauri/WebView2 桌面 GUI 视觉与键盘焦点复核；
- 隔离 VM 下 NSIS `/S` 静默安装与卸载矩阵实测。
