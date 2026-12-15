# 拾穗 1.5.0.1 发布验收记录（发布日 2026-12-14）

> 归档整理：2026-12-16。本文件只做历史事实归档，区分“本轮可复核”与“PLAN/发布记录（原始日志未归档）”。本轮未重新发布或复验 1.5.0.1。

## 本轮可复核的事实（2026-12-16 读取/计算）

- 发布说明：`CHANGELOG.md` 的 `## [1.5.0.1] - 2026-12-14` 条目（本地 SQLite 增量底座、可执行数据源路由、数据补齐、罗盘 ETF 产品层、设置页数据健康等）。
- 版本与提交：annotated tag `v1.5.0.1`（tag 对象 `908224df8255ae49332b1c745d01d6241bac8988`）解引用到提交 `8643e12`（`8643e1266bfda249c46aa3d6781277d86a2ba0e8`，2026-12-14T17:54:21+08:00，`chore(release): prepare 1.5.0.1`；该提交只改 `CHANGELOG.md`、`installer/setup.nsi`、`installer/version.4th` 三个文件）。
- 构建清单 `dist/build-manifest-1.5.0.1.json`：`version=1.5.0.1`、`version_short=1.5.0`、`build_source_commit=8643e1266bfda249c46aa3d6781277d86a2ba0e8`、`source_clean=true`、`built_at=2026-12-14T17:57:48.1142750+08:00`、`target_triple=x86_64-pc-windows-msvc`、`setup_name=Shisui-Setup-1.5.0.1.exe`、`setup_size=26432093`、`sha256=ca73013979557d785beafe13f48ba422f6d7ab6606d06310d5c18d3d014ae9a4`、`target_exe_sha256=payload_exe_sha256=9ad939f0469bf72574d9ed46eff2a05f1660517f259cd2df81ef840dea721ac1`、ECharts 5.5.1 / ZRender 5.6.0、`archive_check=OK`。
- 安装包 `dist/Shisui-Setup-1.5.0.1.exe` 在本机存在，长度 26,432,093 B；本轮 `Get-FileHash -Algorithm SHA256` 得到 `CA73013979557D785BEAFE13F48BA422F6D7AB6606D06310D5C18D3D014AE9A4`，与清单及 PLAN 记录一致。
- 本轮读取时本地 `origin/main` 引用仍指向 `8643e12`，`git status -sb` 显示本地 `main` 领先 `origin/main`（文档收尾提交前为 ahead 13，提交本报告后加 1）。这只是本地引用状态；本轮未向远端查询。

## 历史发布记录（项目记录，原始日志未归档）

- PLAN §0/§13（2026-12-14）记录：1.5.0.1 发布；门禁 `TEST_OK`（§13 原文 Rust 499 / node 165），release smoke `SMOKE_OK`；本地更新源已签名并独立验证；`main`/tag `v1.5.0.1` 已推；GitHub Release `v1.5.0.1`（Latest）；CI run 49260413170 成功。
- 口径说明：PLAN §12 T1 另有 `node --test` 172/172 的记录（2026-12-14 契约互检当时口径）；它与 §13 的 node 165 口径/时点不同，仓库内没有保留原始门禁日志，不能据此互相覆盖。因此本记录不把 node 总数当作本轮复核事实；Rust 499、`TEST_OK`/`SMOKE_OK` 也均来自项目历史记录，而非本轮重跑。
- 仓库内未发现此前专用于 1.5.0.1 的验收报告，`git ls-files` 也未发现 1.5.0.1 的原始门禁/CI 日志（本次整理时检查）。

## NOT_RUN（2026-12-16 本轮未执行）

- 未重新执行 1.5.0.1 的 CI、release smoke 或安装包签名/哈希的外部门禁；只做了本地文件存在性、大小与 SHA-256 计算。
- 未联网查询 GitHub Release、远端 `origin/main`、tag 或 CI run 49260413170 的当前状态；以上只引用发布当时记录。
- 未在该安装包上执行安装/升级/卸载、桌面壳真实交互、本地更新源签名复验。
- 未验证第二 Windows 用户、真实在线数据源。
- 1.5.0.2 发布准备、构建、发布均未开始（等待用户明确指示）。
