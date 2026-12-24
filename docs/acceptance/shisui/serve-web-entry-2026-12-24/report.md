# 本机网页版入口（--serve-web）实现与验收记录（2026-12-24）

> 注：本记录为实现阶段、1.5.7.2 发布前的验收存档；2026-12-24 已按 **1.5.7.2** 正式发布、安装到 `E:\Shisui` 并切换桌面快捷方式，发布/安装/快捷方式事实见 [1.5.7.2 发布安装验收](1.5.7.2-2026-12-24/report.md)。

- **日期**：2026-12-24（Asia/Shanghai）
- **基线**：`f56c231c8723e76fe6a91f22f88c5eb15220a707`（v1.5.7.1 发布验收记录）
- **本轮代码提交**：`c4923c1f40150aa383aea6f94d14dd0a6fb14753`（`feat(serve): add --serve-web with shared writer lock and auto-exit`）
- **版本口径**：未改版本号（Cargo/tauri `1.5.7`、`installer/version.4th=1`、运行版本 `1.5.7.1`）；未构建安装器、未改 `E:\Shisui`、未改桌面快捷方式、未 push、未发布/建 tag。
- **范围**：新增真正可由桌面快捷方式启动的本机网页版入口 `--serve-web`；桌面版与网页版跨进程单写者锁；内嵌前端资源；浏览器页面 presence 与自动退出。

## 1. 改动文件

| 文件 | 内容 |
| --- | --- |
| `src-tauri/src/serve.rs` | `--serve-web` 参数解析与执行；内嵌资源来源 `TauriEmbeddedAssets` / `validate_web_assets`；`static_file` 复用路径清理/扩展名白名单/CSP/token 注入并只在网页模式注入 presence meta+script；`ServePresence` / `PresenceGuard` 状态机；`/api/serve-presence` SSE 流式路由；`resolve_web_data_dir` 与 `acquire_desktop_data_dir_lock` 共用数据目录锁；原生 MessageBox 错误提示与 `report_web_error`。 |
| `src-tauri/src/main.rs` | 桌面壳在 `Builder::build()` 完成单实例插件检查之后、`app.run()`/创建 WebView2 之前获取共享 `.serve.lock` 并全程持有；占用时日志 + 原生消息框 + exit 2。 |
| `src-tauri/src/cli.rs` | 新增 `HeadlessInvocation::ServeWeb`，优先级在普通 `--serve` 之前；启动失败经 `report_web_error` 呈现。 |
| `src-tauri/Cargo.toml` / `Cargo.lock` | 增加已锁定版本 `futures-util = "0.3"` 与 tokio `sync/time` feature；无版本号变化。 |
| `src/serve-presence.js` | 仅由网页模式注入的页面 presence 客户端：带 token 的流式 `fetch`、`pagehide` abort、`pageshow(persisted)` 重连、generation 防旧连接重复调度；不依赖 `setInterval`。 |
| `tests/serve-presence.test.js` | Node VM 测试 6 项：无 meta 不启用、token 不入 URL、pagehide 不重连、异常流 500ms 重试、bfcache 重连且旧流不重复、无 `setInterval`。 |
| `scripts/test_serve_web.ps1` | 真实进程集成测试（隔离 `APPDATA`）：嵌入资源/CSP/token、401、双连接、同目录锁冲突 exit 1、关一个不误退、宽限内重连取消退出、最后断开 ≤5s 自动 exit 0、锁释放后重启、RST/无 pagehide 断开退出、可选 `-TestDesktopConflict` 验证桌面入口 exit 2。 |
| `scripts/test.ps1` | 把 `src/serve-presence.js` 纳入 `node --check`、`tests/serve-presence.test.js` 纳入 Node 测试、`scripts/test_serve_web.ps1 -TestDesktopConflict` 接入 `-Smoke` 门禁。 |
| `README.md` / `CHANGELOG.md` / `docs/PLAN.md` | 网页模式文档、`[Unreleased]` 记录、§13 变更记录（均标注未发布/未改版本）。 |

## 2. 方案选择与边界

### 2.1 选择：Tauri 内嵌资源（不采用安装器复制 `src/`）

- 使用 `tauri::generate_context!()` 生成的 `Context<Wry>` 与其 `assets()` 提供页面；`TauriEmbeddedAssets::get` 通过 `AssetKey::from(Path::new(rel))` 查找。已安装目录不依赖 `src/`、不依赖仓库路径，也不接受 `--web-dir`。
- 资源服务继续走同一 `static_file` 路径：URL 解码、拒绝反斜杠/NUL/`..` 段、扩展名白名单（`html/css/js/png/ico/svg/json/woff2`）、CSP `default-src 'self'; script-src 'self'; ...`、no-store、nosniff、X-Frame-Options。网页模式仅额外注入：
  `<meta name="shisui-serve-presence" content="1"><script src="/serve-presence.js" defer></script>`。
- 启动前 `validate_web_assets` 校验内嵌 `index.html` 与 `serve-presence.js`，缺失则以 `WEB_ASSETS_MISSING_INDEX` / `WEB_ASSETS_MISSING_PRESENCE_SCRIPT` 报错（经原生错误框可见）。
- **理由**：无需改 NSIS/安装清单/归档校验/卸载清单，安装目录保持干净；普通 `--serve` 的 `--web-dir` 与隔离语义不变。

### 2.2 跨进程单写者锁

- 桌面版与 `--serve-web` 共用已有 `store::ServeDataDirLock`（数据目录下 `.serve.lock`，Windows 独占 `share_mode(0)`，进程崩溃/退出由 OS 自动释放，不依赖清理文件）。
- 网页模式固定解析真实用户数据目录 `default_app_data_dir()`（`%APPDATA%\\ashare-quant`），拒绝 `--data-dir` 与 `--web-dir`；锁被占用时返回错误「桌面版拾穗正在运行，请先退出后再打开网页版（若已有网页版窗口，请先关闭全部网页版页面）。」，CLI 以 exit 1 退出，非测试环境同时显示原生 MessageBox。
- 桌面壳顺序：`tauri::Builder::build(context)` 内部先执行单实例插件（已有桌面版时第二实例仍按原行为聚焦已有窗口并 exit 0）→ 获取同一把数据目录锁 → `app.run()` 创建 WebView/窗口。锁被网页版占用时在 WebView2 初始化之前显示「网页版拾穗正在运行，请先关闭浏览器中的网页版页面后再打开桌面版。」并 exit 2，避免之前实测出现的 WebView2 HRESULT 0x800700AA 资源占用 panic。
- **兼容边界**：当前已安装的 `E:\Shisui\Shisui.exe` 为旧 1.5.7.1，不含此锁；新网页版只有在桌面版也升级到本轮代码后才能真正互斥。本轮未更新 `E:\Shisui`，请勿用新网页版指向真实用户目录与旧已安装桌面版同时运行。

### 2.3 浏览器 presence 与退出协议

- 网页模式首页注入 presence 标记；`serve-presence.js` 以 `fetch('/api/serve-presence', { headers: { 'x-shisui-token': token } })` 保持一个流式 GET 连接（SSE `text/event-stream`，服务端每 500ms 写 `: ping\n\n`）。每个活跃页面/标签一条连接，服务端 `ServePresence` 以 `active` 计数；连接结束/Drop `PresenceGuard` 归还计数。
- 首次连接前不计时退出；任一关闭导致 `active` 归零时记录 `zero_since`；归零持续 2.5s（`WEB_PRESENCE_GRACE`）后 `should_exit_at` 只返回一次 true，`serve` 接受循环退出、listener 关闭、`run_web_from_args` 返回 Ok、CLI exit 0，进程退出释放锁。宽限内新连接清除 `zero_since`，刷新/页内跳转不误退。
- 多标签页由活跃连接数表达：只关部分标签时 active > 0，不启动宽限；只有最后一个连接断开才启动宽限。
- 不依赖 `pagehide`/JS 心跳：页面关闭后浏览器关闭 TCP 连接；即便浏览器强杀、崩溃或 RST/无 pagehide，下一次 500ms 心跳写入失败或 hyper 感知断开使响应体 Drop，计数归零。页面脚本不依赖 `setInterval`，后台标签页定时器节流不会造成误退；脚本只在页面存活时因异常断流 500ms 后重连。
- `pagehide` 主动 abort 当前 fetch；`pageshow(persisted)` 使用 generation 计数器重连，旧连接的结束回调不会重复调度连接。
- **边界**：这是本机 HTTP/浏览器连接存在性协议，不是远程网络许可/公网服务；如果浏览器进程一直存活但页面脚本被完全禁止执行，连接不会建立，服务会等待而不退出；如果浏览器在页面成功加载前就被强杀，也没有 presence 连接可计数，服务不会自动退出（未实现「首次连接超时」）。以上属于本轮未覆盖的边界。
- 普通 `--serve` 的 `ServeConfig.presence=None`：不注入 presence meta/script，SSE 路由返回 404/不计数，保持原有手动停止与隔离行为。

### 2.4 启动体验

- `--serve-web` 默认 `--open`：沿用 `open_browser` 以 `explorer.exe <url>` 打开默认浏览器（不启动 PowerShell、不弹控制台窗口、URL 不含 token）；release exe 为 Windows GUI 子系统，Token 仅注入首页 meta，后续 API/presence 通过请求头传递。
- 测试用 `--no-open` 可禁止打开浏览器；正常使用不需要。`SHISUI_SERVE_WEB_NO_DIALOG=1` / `SHISUI_DESKTOP_NO_DIALOG=1` 仅供自动化测试抑制原生弹窗；生产不要设置。
- 错误可见性：网页模式启动失败（锁冲突、内嵌资源缺失、绑定失败等）写 stderr，并默认弹出原生 Win32 MessageBox；桌面版锁冲突同样默认原生 MessageBox + exit 2。

## 3. 测试与验收证据

### 3.1 新增 Rust 单测与 Node 测试

新增 Rust 测试（位于 `serve.rs` / `cli.rs`）：
1. `serve_web_args_default_to_random_port_open_and_reject_overrides`：默认随机端口/默认打开、`--no-open`、端口参数、拒绝 `--data-dir`/`--web-dir`/`--serve`，并回归普通 `--serve` 参数入口。
2. `web_and_desktop_data_dir_locks_are_mutually_exclusive`：网页占→网页拒绝、网页占→桌面拒绝、桌面占→网页拒绝、释放后可再获取，并断言用户可见提示文本。
3. `presence_state_tracks_tabs_reconnect_grace_and_single_shutdown`：无连接不退出、双连接、关闭一个不退出、归零宽限、宽限内重连取消、超时只触发一次。
4. `embedded_assets_are_served_with_security_headers_token_and_presence_only_in_web_mode`：网页模式注入 token/presence/script，普通 serve 不启用 presence；CSP、JS Content-Type；`../`、`%2e%2e`、反斜杠穿越、禁止扩展名、缺失资源均 404。
5. `validate_web_assets_requires_index_and_presence_script`：缺 index / 缺 presence 脚本错误码与齐全通过。
6. `serve_web_is_classified_before_serve`：`--serve-web` 分类优先于 `--serve`。

Node 测试 `tests/serve-presence.test.js`：6 项全部通过（无 meta 不启用；token 不进 URL/正确 header；pagehide abort 且无重连；流意外结束 500ms 重试；bfcache pageshow 重连且旧流不重复调度；不含 setInterval）。

### 3.2 门禁（debug，`scripts/test.ps1 -Smoke`）

执行：

```powershell
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/test.ps1 -Smoke -NodePath "C:\Users\31948\.dsh\dsh-runtimes\dsh-next-primary-runtime\dependencies\node\bin\node.exe"
```

结果：**PASS**（日志 `target/serve-web-gate.log`；`FINAL_GATE_EXIT=0`）：

- `cargo clippy --offline --locked --all-targets -- -D warnings`：通过，0 警告；
- Rust `shisui`：**629 passed / 0 failed / 1 ignored**（用于命令/测试模块的 623→629，新增 6 项）；`shisui-setup-helper`：**16 passed / 0 failed**；合计 **645 passed / 1 ignored**；
- Node：**11 套件 / 228 项全部通过**（原 10 套件 / 222 项，新增 `serve-presence.test.js` 6 项）；
- `VERSION_INFO_OK 1.5.7.1`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、`SMOKE_OK`、`TEST_OK`；
- 新增真实进程测试在 debug exe 上通过：`LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2529`、`LOCK_RELEASE_RESTART_AND_RST_DISCONNECT_EXIT_CODE=0 ELAPSED_MS=2554`、`LOCK_CONFLICT_DESKTOP_EXIT2_OK`、`SERVE_WEB_PROCESS_TEST_OK`。

### 3.3 release 模式真实进程验证

执行：

```powershell
cd src-tauri
cargo build --release --offline --locked --bin shisui
cd ..
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/test_serve_web.ps1 -ExePath "src-tauri\target\release\shisui.exe" -TestDesktopConflict
```

- 该 release 构建（仅 target 内本地 exe，未走 NSIS/发布脚本）：`shisui.exe` **25,801,728 B**，LastWrite `2026-12-24 15:35:15`，FileVersion/ProductVersion `1.5.7`，SHA-256 `61f65abce0e621c8c09b8213268339218f310797e0ad7255063500759f69dda5`。
- 进程测试日志 `target/serve-web-release-test.log` 全部通过：`SERVE_WEB_PROCESS_TEST_OK`：
  - `EMBEDDED_ASSETS_OK PAGE=200 TOKEN_LEN=64 PRESENCE_SCRIPT=200 CSP=OK`；
  - `PRESENCE_AUTH_401_OK`；
  - `TWO_PRESENCE_CONNECTIONS=OK`；
  - `LOCK_CONFLICT_WEB_EXIT1_OK`（同目录第二个网页版 exit 1，提示桌面版占用）；
  - `MULTI_TAB_STILL_ALIVE_AFTER_ONE_CLOSED=OK`；
  - `RECONNECT_WITHIN_GRACE_CANCELS_EXIT=OK`；
  - `LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=2528`；
  - `LOCK_RELEASE_RESTART_AND_RST_DISCONNECT_EXIT_CODE=0 ELAPSED_MS=2558`（锁释放后可重启，RST/无 pagehide 断开也自动退出）；
  - `LOCK_CONFLICT_DESKTOP_EXIT2_OK`（网页占锁时启动桌面入口 exit 2，非 WebView2 panic）；
  - `DESKTOP_CONFLICT_CLEANUP_OK`。
- 所有测试使用 `target` 内新建的隔离 `APPDATA` 与临时数据目录，不读写真实 `%APPDATA%\ashare-quant` 数据；未替换已安装 `E:\Shisui`，未改桌面快捷方式。

## 4. 手动验证步骤（待用户确认/安装新桌面版后）

1. **隔离进程回归（不改真实数据）**：运行 `scripts/test_serve_web.ps1 -ExePath <新 shisui.exe> -TestDesktopConflict`，应输出全部 marker 并以 0 结束。
2. **真实浏览器本地验证**（确认当前没有旧版桌面版在写同一数据目录；使用新 release exe，不是旧 `E:\Shisui\Shisui.exe`）：
   - 命令行启动 `src-tauri\target\release\shisui.exe --serve-web`（或最终安装后双击新快捷方式），默认浏览器应打开 `http://127.0.0.1:<随机端口>/`，无控制台窗口；
   - 在页面确认持仓/设置等与桌面版同一份数据；再开第二个标签页，关闭一个后服务仍存活；关闭最后一个标签页后约 2.6–3s 内服务退出，任务管理器无残留 `Shisui.exe`；
   - 刷新页面或在 2.5s 内重开页面不误退；重新启动应能立即获得新端口/新 token；
   - 网页版运行时启动新桌面版，应弹原生 MessageBox「网页版拾穗正在运行…」并 exit 2；桌面版运行时启动网页版，应弹「桌面版拾穗正在运行…」并 exit 1。再次双击已运行的桌面版仍应聚焦已有窗口（既有单实例行为）。
3. **发布后切换快捷方式（本轮未做，需用户确认）**：目标 `<新安装目录>\Shisui.exe`，参数 `--serve-web`，图标取新 exe；名称建议「拾穗 · 网页版」，替换旧「拾穗 · 网页预览」（或保留旧快捷方式并改名说明）。快捷方式不需要终端/脚本；浏览器打开与最后页面关闭退出均由 exe 完成。

## 5. NOT_RUN 与未覆盖

- **真实 Tauri/WebView2 桌面正常启动与 GUI 全流程**：本轮只验证了浏览器模式进程、桌面入口锁冲突（exit 2）与既有 smoke；正常桌面版启动后的窗口/托盘/功能及重复启动聚焦行为未在本轮实测（既有单实例代码未改，锁顺序已调整）。
- **真实浏览器/真实 Edge 页面执行**：未完成真实默认浏览器打开、真实页面点击/可视化/页面 JS 端到端；尝试 headless Edge 未取得可复核成功结果，不计 PASS。页面脚本仅有 Node VM 测试与 HTTP 静态资源验证；真实页面首连与显示留待手动验证。
- **原生 MessageBox 视觉**：默认错误提示代码已编译，但自动测试通过环境变量抑制模态框，未截图/点检原生弹窗。
- **普通 `--serve` 与桌面 GUI 全入口**：既有 Rust/Node 测试、smoke 与静态守卫均通过；不覆盖真实 WebView2/联网/OCR/更新安装等历史 NOT_RUN。
- **安装器/发布链**：未运行 `build_release.ps1`、NSIS、签名更新源、push、tag、GitHub Release；未改 `E:\Shisui`、`latest.json`、`installer/version.4th`、版本号、安装器与旧快捷方式。
- **已知协议边界**：浏览器在页面成功加载前被强杀或始终不执行页面脚本时，不存在 presence 连接，服务不会自动退出（未实现首次连接超时）；浏览器保持存活但页面脚本被完全禁用时同样不会自动退出；远程网络/多用户场景不在本机 127.0.0.1 单用户入口范围。
- **旧版本互斥边界**：已安装旧 1.5.7.1 桌面版无共享锁；在用户批准发布并升级桌面版前，新网页版与旧桌面版同时使用真实数据目录不受本轮锁保护。

## 6. 发布建议（待用户确认）

- 按仓库最新约定（小更新只递增四段）：建议下一次发布为 **1.5.7.2**（Cargo/tauri 仍 `1.5.7`、`installer/version.4th=2`、PE `1.5.7.2`、Web `1.5.7-web`），更新桌面版与本地签名更新源一并交付；若用户将其视为新功能小版本，可采用三段 **1.5.8**（`version.4th=0`）。本轮均未改。
- 发布时需同时安装新桌面版（含共享锁）并把桌面快捷方式切到新 exe 的 `--serve-web`；快捷方式切换、发布、安装需用户单独确认。
