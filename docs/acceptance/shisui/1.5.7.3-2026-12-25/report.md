# 1.5.7.3 四段小步修复、发布与安装验收（2026-12-25）

- **版本口径**：`1.5.7.3`（`Cargo/tauri = 1.5.7`、`installer/version.4th = 3`、PE `1.5.7.3`、Web `1.5.7-web`；四段小步更新：不打 tag、不建 GitHub Release）
- **修复提交**：`1769a93`（`fix(serve): start presence before bridge.js removes token`）
- **发布源码提交**：`14630774e9fdb870c643b312aa3b78df255157f2`（`chore(release): prepare 1.5.7.3`，已推送 `origin/main`）
- **用户反馈**：双击「拾穗 · 网页版」弹出「桌面版拾穗正在运行，请先退出后再打开网页版」，但用户未打开任何拾穗程序。

---

## 1. 根因与修复

### 现象与现场

- 检查发现 **残留进程 PID 18548**：`E:\Shisui\Shisui.exe --serve-web`，启动于 **2026-12-24 17:10:16**，父进程为 explorer（桌面快捷方式），仍在监听 `127.0.0.1:58001`，无浏览器 ESTABLISHED 连接，但持有 `%APPDATA%\ashare-quant\.serve.lock`。因此 2026-12-25 再次双击被正确判定「锁被占用」，误报桌面版占用。
- 已确认用户当天没有打开软件；该进程是前一天快捷方式启动后因网页版自动退出失效遗留的孤儿进程。诊断后已强制结束 PID 18548 并确认锁释放。

### 根因

- `src/bridge.js` 在页面底部加载时读取 `meta[name="shisui-serve-token"]`，随后**主动删除该 meta**（token 仅保存在闭包中）。
- 1.5.7.2 注入的 `<script src="/serve-presence.js" defer></script>` 带 `defer`：浏览器先执行完解析期脚本（包括页面底部的 `bridge.js`），之后才执行 defer 脚本。因此 `serve-presence.js` 启动时查不到 token meta，直接 `return`，从未向 `/api/serve-presence` 建立连接。
- `ServePresence` 在「从未连接」状态下 `zero_since=None`，不会退出；浏览器关闭后服务仍监听并持锁，后续启动便出现虚假的「桌面版正在运行」。

### 修复（`1769a93`）

- 将网页模式注入改为 `<meta name="shisui-serve-presence" content="1"><script src="/serve-presence.js"></script>`（移除 `defer`），在 head 中同步执行，早于底部 `bridge.js` 删除 token meta；脚本在闭包中捕获 token 后发起带 `x-shisui-token` 的 SSE fetch。
- Rust 资源服务测试新增断言：注入存在且**不含 `defer`**；`serve-presence.js` 位于 `bridge.js` 之前。
- 新增真实浏览器回归 `scripts/test_serve_web_edge.js`：使用隔离 `APPDATA` 与临时 Edge profile，启动 headless Microsoft Edge、CDP 验证页面标题/scripts 顺序/token meta 已被 bridge 消费/页面打开期间服务存活，关闭浏览器后断言服务 5s 内 exit 0。
- **真实 Edge 实测确认根因已消除**：debug 版 2557ms exit 0；release 版 2535ms exit 0；安装后的 `E:\Shisui\Shisui.exe` 2582ms exit 0。

---

## 2. 门禁、CI 与构建

| 验证项 | 结果 | 关键证据 |
| --- | --- | --- |
| 隔离本地门禁（`scripts/test.ps1 -Smoke`） | **PASS** | `VERSION_INFO_OK 1.5.7.3`、`clippy -D warnings` 0 警告、Rust `629 + 16 = 645 passed / 0 failed / 1 ignored`、Node 11 套件 `228 passed`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、`SMOKE_OK` / `SERVE_WEB_PROCESS_TEST_OK` / `TEST_OK` |
| GitHub Actions CI（`1463077`） | **PASS** | Run [51744335503](https://github.com/xiu-xinba/shisui/actions/runs/51744335503)：`success` |
| 正式构建（`installer/build_release.ps1`） | **PASS** | `SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`、`ARCHIVE_LICENSE_FILES=643`、`OCR_FILES=4`、`RELEASE_OK` |
| Release 二进制冒烟（`scripts/smoke_release.ps1`） | **PASS** | `VERSION_INFO_OK 1.5.7.3`、`SMOKE_OK` |
| Release 二进制进程测试（`test_serve_web.ps1 -TestDesktopConflict`） | **PASS** | `LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2520`、`RST_DISCONNECT...ELAPSED_MS=2517`、锁冲突网页 exit 1/桌面 exit 2、`SERVE_WEB_PROCESS_TEST_OK` |
| Release 二进制真实 Edge 测试 | **PASS** | `EDGE_PAGE_LOADED=OK`、`TOKEN_META_CONSUMED=OK`、`SCRIPT_ORDER=OK`、`EDGE_LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2535`、`SERVE_WEB_EDGE_TEST_OK` |

### 产物指纹

| 产物 | 大小 / 版本 | SHA-256 |
| --- | --- | --- |
| `dist/Shisui-Setup-1.5.7.3.exe` | 27,840,295 B（FileVersion `1.5.7.3`） | `e52f876fcab375cd3ebe2f126f06d9a0fe180ace1ed7211e3d0e921cebf19dc6` |
| `dist/Shisui/Shisui.exe` / `E:\Shisui\Shisui.exe` | 25,801,728 B（FileVersion `1.5.7`，运行版本 `1.5.7.3`） | `ff7fc3ef6891f18bb3a91980dff4e101b07bf40b6df83da007ecc2d061498e6b` |
| `dist/Shisui/shisui-setup-helper.exe` / `E:\Shisui\shisui-setup-helper.exe` | — | `6e10049a30b4e7aed8e52a2c2f0573fb5cefa3dc63df75fb882a504491cbabff` |
| `dist/build-manifest-1.5.7.3.json` | `build_source_commit=1463077...`、`source_clean=true`、`archive_check=OK` | — |
| `%APPDATA%\ashare-quant\updates\Shisui-Setup-1.5.7.3.exe` | 27,840,295 B | 与安装包一致 `e52f876f...dc6` |
| `%APPDATA%\ashare-quant\updates\latest.json` | `version=1.5.7.3`、`sig_len=128` | `6f7d47ad73c14f16da43c1d425c3793156f9c0d898fd780980567a02a1cef32f` |

- 已发布至本地签名更新源：`published v1.5.7.3 -> C:\Users\31948\AppData\Roaming\ashare-quant\updates`、`PUBLISHED_COMMIT=14630774...`；`latest.json` 字段 version `1.5.7.3`、file `Shisui-Setup-1.5.7.3.exe`、sha256 `e52f...`、size 27,840,295、notes「1.5.7.3：修复真实浏览器网页版自动退出（presence 脚本先于 bridge.js 捕获 token；关闭最后页面后自动退出）」；使用内置公钥独立 OpenSSL 验签输出 **`Signature Verified Successfully`**。

---

## 3. 安装与最终核对

- 静默升级安装：`dist/Shisui-Setup-1.5.7.3.exe /S /D=E:\Shisui`，**exit 0**；安装前无运行中的 Shisui 进程。
- 安装后：
  - `E:\Shisui\Shisui.exe` SHA-256 `ff7fc3ef...e6b` 与构建 payload 一致；helper 哈希一致；
  - 注册表 `DisplayVersion=1.5.7.3`、`InstallLocation=E:\Shisui`；
  - `E:\Shisui\Shisui.exe --version-info` 输出 `1.5.7.3`；
  - `.serve.lock` 可用独占方式打开（锁已释放）；无残留 Shisui 进程。
- 真实数据未改动：`%APPDATA%\ashare-quant\shisui.db` 大小 4,124,672 B、修改时间 `2026-12-24 17:10:19`、SHA-256 `e08fb79e1d2f99308e6383deaacedfe45010d8697425ebd81fe585bcbbe3f956`，安装前后一致。
- 已安装 exe 的真实 Edge 隔离测试：`EDGE_LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2582`、`SERVE_WEB_EDGE_TEST_OK`（隔离 `APPDATA` 与临时 Edge profile，不碰真实数据）。
- 已安装 exe 的隔离进程测试：`LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2548`、`RST/重启 ELAPSED_MS=2553`、`SERVE_WEB_PROCESS_TEST_OK`。
- 桌面快捷方式未变动且保持正确：`D:\Desktop\拾穗 · 网页版.lnk` → Target `E:\Shisui\Shisui.exe`，Arguments `--serve-web`，Icon `E:\Shisui\Shisui.exe,0`；旧「拾穗 · 网页预览」快捷方式不存在；保留「拾穗.lnk」。

---

## 4. 使用与边界

- 现在双击「**拾穗 · 网页版**」应正常启动新 1.5.7.3 的网页版并打开默认浏览器；关闭最后一个浏览器标签页后约 2.5–3s 服务自动退出、释放锁；不会再遗留 17:10 那种后台进程（旧 1.5.7.2 留下的 PID 18548 已清理）。
- 若桌面版「拾穗」正在运行，网页版会按设计提示冲突并退出 1；先退出桌面版即可。
- **NOT_RUN**：
  - 未自动打开用户真实默认浏览器做人工点击/视觉检查（真实浏览器路径使用 headless Microsoft Edge + CDP + 隔离数据目录验证；实际双击体验待用户确认）。
  - 未实测通过应用内 `/UPDATEVIEW` 从 1.5.7.2 → 1.5.7.3 升级（本轮仍用 NSIS `/S` 原地安装；更新源已签名发布并独立验签）。
  - 未测真实 NSIS 卸载、回滚演练、隔离 VM/第二用户矩阵、正常桌面 GUI 全流程和原生 MessageBox 视觉。
  - 已知边界不变：浏览器在页面成功加载前被强杀/完全不执行页面脚本时不会建立 presence 连接，未实现首次连接超时。
- 按四段小步约定，本次未创建 Git tag、未建 GitHub Release；`main` 已推送，本地签名更新源已切换为 1.5.7.3。
