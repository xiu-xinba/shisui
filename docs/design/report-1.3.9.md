# 拾穗 v1.3.9 · 更新可视安装（对齐 ZCode 安装体验）

- 需求：应用内更新时展示与 ZCode 安装器一致的「安装进度窗口」——绿色进度条 + 滚动的文件展开日志（输出目录/抽取文件/创建文件夹/复制到…），品牌图标、可取消。
- 版本：1.3.8 已发布（同版本不同哈希会被发布脚本按设计拒绝），本功能以 **1.3.9** 发布；1.3.8 内容随本包一并到达（1.3.5 安装版从未安装过 1.3.8）。

## 实现

1. **setup.nsi 新增 `/UPDATEVIEW` 可视安装模式**（更新助手专用）：
   - `.onInit` 用 `${GetOptions} "$CMDLINE" "/UPDATEVIEW"` 置位 `$UpdateView`；
   - MUI 页链上 `MUI_PAGE_CUSTOMFUNCTION_PRE` 预回调对 欢迎页/组件页/目录页/完成页 `Abort` 跳过——**InstFiles 不跳过**：绿色进度条 + `ShowInstDetails show` 的文件展开日志自动运行，无需任何点击；窗口标题 `Caption "拾穗 安装"`、右上角拾穗图标；
   - InstFiles 为最后一个显示页，安装完成后自动退出，更新助手接管版本校验与重启；
   - 中途点「取消」= 失败退出（非 0），走既有的 interrupted/pending 恢复链路；
   - `/S` 静默路径保持不变（脚本/自检继续可用）。
2. **update.rs 更新助手**：安装器启动参数 `/S` → `/UPDATEVIEW`；单测断言同步（含反向断言：不得再出现 `ArgumentList "/S"`）。
3. **update-ui.js 更新卡**：提示语改为「点击后先校验再启动安装；安装时会出现『拾穗 安装』进度窗口，显示文件展开日志，完成或取消都无需其他操作」。

## 关键时效说明（如实）

- **1.3.5 → 1.3.9 这次更新仍会是静默安装**：更新助手的启动逻辑嵌在「发起更新的那个版本」里，1.3.5 的旧助手仍传 `/S`。
- **从 1.3.9 起**，之后每次应用内更新（如 1.3.10）都会弹出可视安装窗口——即你要的 ZCode 式体验从下一次更新开始生效。

## 验证

- `scripts/test.ps1`：**TEST_OK**（Rust 195 passed / 0 failed；Node 36 passed；`SETUP_FLOW_SELFTEST_OK` 已扩展 /UPDATEVIEW 锚点：参数检测、四个跳过函数、InstFiles 前无 skip_finish、Finish 前必须是 skip_finish）。
- `RELEASE_OK`：makensis 编译通过（新页链语法有效）。
- **NOT_RUN（如实）**：/UPDATEVIEW 真实窗口的实机观察——在宿主机真跑会写入真实注册表/覆盖已安装的 1.3.5（禁入）；静态锚点 + NSIS 页语义 + 编译验证覆盖逻辑正确性，真实窗口将在下一次（1.3.10）更新时由你亲眼验收。

## 发布（本机更新源）

| 项 | 值 |
| --- | --- |
| 代码提交 | `0238b47` |
| Shisui-Setup-1.3.9.exe SHA256 | `fd87044132f24bc13414701645b89bcd3550d17b86f8aa874dedea96fccf935d` |
| SETUP_SIZE | 24,813,797 字节 |
| 内嵌 Shisui.exe SHA256（7z 验证） | `c9fcfecf857a62ea25294e586bb958fae8b0a7cbfe24a92fb1d4c11b29780d06`，FileVersion 1.3.9 |
| 已发布 | latest.json → 1.3.9（2026-11-23）；1.3.8 未被安装即被取代 |
