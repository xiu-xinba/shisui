# 1.5.7.2 四段小步发布、安装与桌面网页版快捷方式验收报告（2026-12-24）

> 后续（2026-12-25）：真实浏览器验收发现本版注入的 presence 脚本带 `defer`，晚于页面底部 `bridge.js` 删除 token meta，导致网页版未建立 presence、关闭页面后服务残留并引发再次启动误报「桌面版正在运行」。该缺陷已由 **1.5.7.3** 修复（`1769a93` / `1463077`，true Edge 验证通过）；本报告保留 1.5.7.2 当时事实。详见 [1.5.7.3 修复与发布验收](1.5.7.3-2026-12-25/report.md)。

- **版本口径**：`1.5.7.2`（`Cargo/tauri = 1.5.7`、`installer/version.4th = 2`、安装器 PE `1.5.7.2`、payload FileVersion `1.5.7`、Web `1.5.7-web`；四段小步更新：不打 Git tag、不建 GitHub Release）
- **发布源码提交**：`99e5e08f585987760e9a19e2f0c54cf2b123935b`（`chore(release): prepare 1.5.7.2`，已推送至 `origin/main`）
- **实现提交**：`c4923c1f40150aa383aea6f94d14dd0a6fb14753`（`feat(serve): add --serve-web with shared writer lock and auto-exit`）；实现验收见 [serve-web-entry-2026-12-24](serve-web-entry-2026-12-24/report.md)
- **发布范围**：本机网页版入口 `--serve-web` 正式随 1.5.7.2 发布；更新本地签名更新源；静默升级安装 `E:\Shisui`；桌面快捷方式切换为 `E:\Shisui\Shisui.exe --serve-web`。

---

## 1. 本版交付内容

- **真正可由桌面快捷方式启动的本机网页版**：`--serve-web` 固定真实用户数据目录 `%APPDATA%\ashare-quant`，Tauri 内嵌前端资源，随机端口只绑 `127.0.0.1`，默认用默认浏览器打开 `http://127.0.0.1:<port>/`（token 不进入 URL、无控制台窗口）。
- **桌面版 ↔ 网页版共享写者锁**：桌面壳在单实例检查后、WebView2 创建前获取 `.serve.lock`；网页版占锁时桌面版原生提示并 exit 2，桌面版占锁时网页版原生提示并 exit 1；普通 `--serve --data-dir` 隔离语义不变。
- **presence 自动退出**：网页模式注入 `src/serve-presence.js`；带 token 的 SSE `GET /api/serve-presence` 连接（500ms 心跳）；最后连接断开后宽限 2.5s 自动关闭 listener、释放锁、exit 0；多标签/宽限内刷新重连/RST 无 `pagehide` 断开均有界退出。
- **桌面快捷方式**：桌面原「拾穗 · 网页预览」静态 `file://` 入口已替换为「**拾穗 · 网页版**」：`E:\Shisui\Shisui.exe --serve-web`。

---

## 2. 门禁、CI 与产物校验

| 验证项 | 结果 | 关键证据 |
| --- | --- | --- |
| 隔离本地门禁（`scripts/test.ps1 -Smoke`） | **PASS** | `VERSION_INFO_OK 1.5.7.2`、`clippy -D warnings` 0 警告、Rust `629 + 16 = 645 passed / 0 failed / 1 ignored`、Node 11 套件 `228 passed / 0 failed`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、`SMOKE_OK` / `SERVE_WEB_PROCESS_TEST_OK` / `TEST_OK` |
| GitHub Actions CI（`99e5e08`） | **PASS** | Run [51549678496](https://github.com/xiu-xinba/shisui/actions/runs/51549678496)：`success`（`main` 已推送） |
| 正式构建（`installer/build_release.ps1`） | **PASS** | `SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`、`ARCHIVE_LICENSE_FILES=643`、`OCR_FILES=4`、`RELEASE_OK` |
| Release 二进制隔离冒烟（`scripts/smoke_release.ps1`） | **PASS** | `VERSION_INFO_OK 1.5.7.2`、`SERVE_REAL_APPDATA_REJECTED`、`SERVE_DATA_DIR_IN_USE_OK`、`SERVE_UNAUTHORIZED_401_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`、`ETL_DRY_RUN_CLOSED_OK`、`ETL_DRY_RUN_TRADING_OK`、`SMOKE_OK` |
| Release 二进制网页版进程测试（`scripts/test_serve_web.ps1 -TestDesktopConflict`） | **PASS** | `EMBEDDED_ASSETS_OK`、`PRESENCE_AUTH_401_OK`、`TWO_PRESENCE_CONNECTIONS=OK`、`LOCK_CONFLICT_WEB_EXIT1_OK`、`RECONNECT_WITHIN_GRACE_CANCELS_EXIT=OK`、`LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2526`、`LOCK_RELEASE_RESTART_AND_RST_DISCONNECT_EXIT_CODE=0 ELAPSED_MS=2553`、`LOCK_CONFLICT_DESKTOP_EXIT2_OK`、`DESKTOP_CONFLICT_CLEANUP_OK`、`SERVE_WEB_PROCESS_TEST_OK` |
| 本地签名更新源（`installer/publish_update.ps1`） | **PASS** | 发布到 `%APPDATA%\ashare-quant\updates`；OpenSSL 独立 Ed25519 验签输出 **`Signature Verified Successfully`** |
| 安装到 `E:\Shisui`（NSIS `/S /D=E:\Shisui`） | **PASS** | 安装器 exit 0；注册表 `DisplayVersion=1.5.7.2`、`InstallLocation=E:\Shisui`；`Shisui.exe --version-info` 输出 `1.5.7.2` |
| 已安装 exe 网页版进程测试 | **PASS** | 针对 `E:\Shisui\Shisui.exe` 运行隔离 `test_serve_web.ps1 -TestDesktopConflict`：全部通过，最后标签 `2524ms`，RST/重启 `2548ms` |
| 桌面快捷方式 | **PASS（结构核对）** | 新 `D:\Desktop\拾穗 · 网页版.lnk` 目标 `E:\Shisui\Shisui.exe`、参数 `--serve-web`、工作目录 `E:\Shisui`、图标 `E:\Shisui\Shisui.exe,0`；旧 `拾穗 · 网页预览.lnk` 已删除 |

### 产物指纹清单

| 产物 | 大小 / 版本 | SHA-256 |
| --- | --- | --- |
| `dist/Shisui-Setup-1.5.7.2.exe` | 27,838,669 B（FileVersion `1.5.7.2`） | `a4759bf576a12e1e8938faed439d3f11d097bedb3fa7062fb86e8409e31e3edc` |
| `dist/Shisui/Shisui.exe` / `E:\Shisui\Shisui.exe` | 25,801,728 B（FileVersion `1.5.7`，运行版本 `1.5.7.2`） | `9a3188938f3b8a27ae8bd0734ea32815d82730dc7a8d690f3194d167c255f171` |
| `dist/Shisui/shisui-setup-helper.exe` / `E:\Shisui\shisui-setup-helper.exe` | — | `cb59d492d8952fa508ccbbd8774b7e38f68f2f487d9834bad8ab7ec9cf0ddd8d` |
| `dist/build-manifest-1.5.7.2.json` | `build_source_commit=99e5e08...`, `source_clean=true`, `archive_check=OK` | — |
| `%APPDATA%\ashare-quant\updates\Shisui-Setup-1.5.7.2.exe` | 27,838,669 B | `a4759bf576a12e1e8938faed439d3f11d097bedb3fa7062fb86e8409e31e3edc`（与安装包一致） |
| `%APPDATA%\ashare-quant\updates\latest.json` | `version=1.5.7.2`, `sig_len=128` | `e8f823574b9be6c1205403c3440350f4d15568d7c27ba1d64b24bc3417ab5759` |

- `latest.json` 字段：`file=Shisui-Setup-1.5.7.2.exe`、`sha256=a4759b...`、`build_source_commit=99e5e08...`、`setup_size=27838669`、`published_at=2026-12-24T16:59:16.8102563+08:00`；签名 `465a6e7b...` 已用内置公钥独立验证。
- 发布采用独立暂存目录 `target/publish-dist-1.5.7.2`（只含本次安装包、清单与 payload），未清理 `dist` 历史版本包；`publish_update.ps1` 输出 `published v1.5.7.2 -> C:\Users\31948\AppData\Roaming\ashare-quant\updates`、`PUBLISHED_COMMIT=99e5e08...`。

---

## 3. 安装、数据与快捷方式核对

- **安装前**：无运行中的 `Shisui.exe`；`E:\Shisui\Shisui.exe` 为旧 1.5.7.1（24,777,216 B，SHA-256 `3c46c52b...c797`）；真实库 `%APPDATA%\ashare-quant\shisui.db` 4,124,672 B、`2026-12-24 16:38:02`、SHA-256 `dd25af93411c3aa1021d3c95bb752e32ba6224837680bd531d082e88fd7d25bb`。
- **安装**：执行 `dist/Shisui-Setup-1.5.7.2.exe /S /D=E:\Shisui`；安装器 **exit 0**，无弹窗/无残留进程。
- **安装后**：`E:\Shisui\Shisui.exe` 25,801,728 B、SHA-256 `9a318893...f171`，与 `dist/Shisui/Shisui.exe` 一致；helper 哈希与构建清单一致；注册表 `DisplayVersion=1.5.7.2`、`InstallLocation=E:\Shisui`；`--version-info` 输出 `1.5.7.2`；无残留 `Shisui.exe` 进程。
- **真实用户数据未被安装改动**：安装后 `shisui.db` 大小、修改时间、SHA-256 与安装前**逐项一致**（`dd25af...d25bb`）。本轮所有进程测试均使用 `target` 下隔离 `APPDATA`。
- **桌面快捷方式**：
  - 新建 `D:\Desktop\拾穗 · 网页版.lnk`：Target=`E:\Shisui\Shisui.exe`，Arguments=`--serve-web`，WorkingDirectory=`E:\Shisui`，Icon=`E:\Shisui\Shisui.exe,0`，Description「拾穗 · 本机网页版（自动打开浏览器，关闭最后页面后退出）」。
  - 删除旧 `D:\Desktop\拾穗 · 网页预览.lnk`（旧 `msedge.exe file:///.../src/index.html` 演示入口）；保留 `D:\Desktop\拾穗.lnk`（桌面版入口）。
- **回退产物**：`dist/Shisui-Setup-1.5.7.1.exe`（SHA-256 `56143375...e5b80`）仍保留在 `dist`，可用于本地回滚；本轮未执行回滚演练。

---

## 4. 使用方式与手动验证

1. 双击桌面「**拾穗 · 网页版**」：应以无控制台方式启动 `E:\Shisui\Shisui.exe --serve-web`，使用真实用户数据目录并自动用默认浏览器打开 `http://127.0.0.1:<随机端口>/`。
2. 浏览器中可打开多个标签页；逐个关闭，最后一个关闭后约 2.5–3s 服务自动退出，任务管理器中无残留 `Shisui.exe`。
3. 刷新页面或在 2.5s 宽限内重新打开不误退；再次双击快捷方式应生成新端口。
4. 网页版运行时启动桌面版「拾穗」，应弹原生提示「网页版拾穗正在运行…」并退出 2；桌面版运行时双击网页版快捷方式，应提示「桌面版拾穗正在运行…」并退出 1。重复启动已运行的桌面版仍由既有单实例机制聚焦存量窗口。
5. 如需回滚旧版：运行 `dist/Shisui-Setup-1.5.7.1.exe` 原位覆盖，并把快捷方式恢复/删除（本轮未执行）。

---

## 5. NOT_RUN 与边界

- **真实双击快捷方式后的默认浏览器打开、页面视觉、真实页面 JS 首连/多标签交互**：本轮只验证快捷方式结构、已安装 exe 与隔离进程/HTTP 客户端；未自动弹出用户默认浏览器做人工点检，真实默认浏览器页面路径为 **NOT_RUN**。
- **通过应用内更新（`/UPDATEVIEW` / 更新清单 UI）从 1.5.7.1 升级到 1.5.7.2**：本轮采用 NSIS `/S` 原地安装；已发布本地签名更新源且验签通过，但未实测应用内触发升级流程（**NOT_RUN**）。
- **真实 NSIS 卸载、隔离 VM 矩阵、第二 Windows 用户、全量安装/卸载回归**：未执行（**NOT_RUN**）；本轮实测了单机标准升级安装与安装后运行时版本/哈希/数据不变。
- **正常桌面 GUI 全流程（窗口、托盘、WebView2、重复启动聚焦已有窗口）**：未做完整 GUI 人工回归（**NOT_RUN**）；已通过门禁/冒烟与文档锁冲突进程测试覆盖桌面入口锁行为。
- **原生 MessageBox 视觉弹窗**：自动测试用环境变量抑制模态框，默认生产提示代码已编译但未截图（**NOT_RUN**）。
- **已知协议边界**：浏览器在页面成功加载前被强杀/不执行页面脚本时不会建立 presence 连接，服务不会自动退出（未实现首次连接超时）；浏览器保持存活但脚本被禁用亦同。
- **发布约定**：按四段小步约定**未创建 Git tag、未创建 GitHub Release**；已推送 `main`（`99e5e08`）并更新本地签名更新源。
