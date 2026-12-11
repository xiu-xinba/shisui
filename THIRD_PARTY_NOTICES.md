# 第三方组件与许可证声明

拾穗桌面版（以下简称“本软件”）在安装包中分发下列第三方组件。项目根目录没有单独的 LICENSE 文件；本文件只列明随包分发的第三方组件及其许可证，不改变各组件原有的授权条件。

**随包提供的许可证资料**（安装目录 `licenses\`，构建时由 `installer/build_release.ps1` 校验齐全）：

- `licenses\APACHE-2.0.txt` —— Apache License 2.0 完整正文（PaddleOCR 模型、ECharts 及多个 Rust crate 使用）
- `licenses\MIT.txt` —— MIT License 完整正文
- `licenses\BSD-3-Clause.txt` —— BSD 3-Clause 完整正文（来源：opensource.org 官方文本）
- `licenses\MPL-2.0.txt`、`licenses\Zlib.txt` —— 对应许可证完整正文
- `licenses\ONNX-Runtime-LICENSE.txt` —— ONNX Runtime 的 MIT 许可证（版权 Copyright (c) Microsoft Corporation）
- `licenses\ONNX-Runtime-ThirdPartyNotices.txt` —— ONNX Runtime 官方第三方声明（含其依赖的来源与许可信息）
- `licenses\ECharts-LICENSE-5.5.1.txt` —— Apache ECharts 5.5.1 的 Apache License 2.0 正文
- `licenses\ECharts-NOTICE.txt` —— Apache ECharts 5.5.1 的 NOTICE（Copyright 2017-2024 The Apache Software Foundation）
- `licenses\ECharts-LICENSE-d3.txt` —— ECharts 内 d3 派生部分的 BSD-3-Clause 许可（Copyright 2010-2016 Mike Bostock）
- `licenses\zrender-LICENSE-5.6.0.txt` —— 内嵌 zrender 5.6.0 的 BSD-3-Clause 许可（Copyright (c) 2017, Baidu Inc.）
- `licenses\crates\<crate>-<version>\` —— 随包进入产物的每个 Rust crate 的 LICENSE / COPYRIGHT / NOTICE 原文副本（构建时从 crates.io registry checkout 复制，与本机实际构建所用版本一一对应；除 `Apache-2.0` / `MIT` / `BSD-3-Clause` / `MPL-2.0` / `Zlib` 外，当前锁定依赖图还包含 `Unicode-3.0`、`BSD-2-Clause`、`ISC`、`CDLA-Permissive-2.0` 许可证的 crate，均按实际版本随目录一并收集）
- `licenses\crates\CARGO-DEPENDENCIES.txt` —— 上述 crate 的完整清单（名称、版本、许可证声明）；registry checkout 里没有 LICENSE 文件的少数 crate 也列在其中并注明。

## 1. PaddleOCR / PP-OCRv4 模型

| 项目 | 内容 |
| --- | --- |
| 组件 | PaddleOCR PP-OCRv4 检测/识别模型与字典 |
| 随包文件 | `assets/ocr/ch_PP-OCRv4_det_infer.onnx`、`assets/ocr/ch_PP-OCRv4_rec_infer.onnx`、`assets/ocr/ppocr_keys_v1.txt` |
| 许可证 | Apache License 2.0（正文见 `licenses\APACHE-2.0.txt`） |
| 版权归属 | Copyright (c) 2020 PaddlePaddle Authors / Baidu |
| 上游项目 | https://github.com/PaddlePaddle/PaddleOCR |
| 说明 | 模型与字典来自 PaddleOCR 上游；本软件仅调用其推理输出，未修改模型权重。 |

## 2. ONNX Runtime

| 项目 | 内容 |
| --- | --- |
| 组件 | ONNX Runtime 动态库（`onnxruntime.dll`） |
| 随包文件 | `assets/ocr/onnxruntime.dll` |
| 许可证 | MIT License（正文见 `licenses\ONNX-Runtime-LICENSE.txt`） |
| 适用声明 | `licenses\ONNX-Runtime-ThirdPartyNotices.txt` |
| 版权归属 | Copyright (c) Microsoft Corporation |
| 上游项目 | https://github.com/microsoft/onnxruntime |
| 说明 | 通过 ORT 的 `load-dynamic` 方式加载，随安装包分发。 |

## 3. Apache ECharts（5.5.1）与内嵌 zrender（5.6.0）

| 项目 | 内容 |
| --- | --- |
| 组件 | Apache ECharts 前端图表库（**实际随包版本 5.5.1**）。构建脚本读取 UMD 导出 `.version="5.5.1"`；bundle 中 `version:"5.6.0"` 是内嵌 zrender 的版本属性，不能当作 ECharts 版本。 |
| 随包文件 | `src/vendor/echarts.min.js`（编译进 Tauri 前端资源） |
| ECharts 许可证 | Apache License 2.0，正文见 `licenses\ECharts-LICENSE-5.5.1.txt`（与 `licenses\APACHE-2.0.txt` 同源） |
| ECharts NOTICE | `licenses\ECharts-NOTICE.txt`（Apache ECharts 5.5.1 官方 NOTICE 原文，Copyright 2017-2024 The Apache Software Foundation） |
| 内嵌 zrender | 版本 5.6.0（bundle 内 `dependencies={zrender:"5.6.0"}`）。zrender 采用 **BSD-3-Clause**，正文与版权行见 `licenses\zrender-LICENSE-5.6.0.txt`（Copyright (c) 2017, Baidu Inc.）。 |
| d3 派生部分 | ECharts 发行包包含 d3 派生代码；按上游 `licenses/LICENSE-d3` 收录 `licenses\ECharts-LICENSE-d3.txt`（Copyright 2010-2016 Mike Bostock，BSD-3-Clause）。 |
| 版权归属 | ECharts：Copyright 2017-2024 The Apache Software Foundation；zrender：Copyright (c) 2017, Baidu Inc.；d3 派生部分：Copyright 2010-2016 Mike Bostock。 |
| 上游项目 | https://github.com/apache/echarts 、 https://github.com/ecomfe/zrender |
| 说明 | 文件头保留了 Apache 许可证声明；构建时同时核对 ECharts 5.5.1 与 zrender 5.6.0，任一不一致直接失败；最终 NSIS 归档内会再次核对上述许可证正文的 SHA256。 |

## 4. Rust / Cargo 依赖

本软件由 Rust 构建，实际随包分发的 crate 由 `src-tauri/Cargo.lock` 锁定。除根 `licenses\` 目录中集中收录的共享正文（`Apache-2.0`、`MIT`、`BSD-3-Clause`、`MPL-2.0`、`Zlib`）外，随包分发的 Rust crate 还会涉及 **`Unicode-3.0`**（如 `icu_*`、`unicode-ident`、`zerovec`、`zerofrom`、`yoke` 等）、**`BSD-2-Clause`**（如 `rav1e`、`av1-grain`、`v_frame`、`zerocopy`）、**`ISC`**（如 `ring`、`rustls-webpki`、`libloading`、`untrusted`、`rustls`）以及 **`CDLA-Permissive-2.0`**（`webpki-roots`）等许可证；这些 crate 的逐包许可证与声明原文会在发布构建时一并收集到 `licenses\crates\<crate>-<version>\`，并完整登记在 `licenses\crates\CARGO-DEPENDENCIES.txt`。构建时脚本会：

1. 用 `cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc` 枚举**实际 Windows 目标**依赖图；
2. **区分「随包」与「仅构建」**：从本包（shisui）出发，沿 **normal 依赖边**做闭包遍历——可达的 crate 视为随包分发；只出现在 dev/build 依赖边的 crate 归为「仅构建」，两者在 `licenses\crates\CARGO-DEPENDENCIES.txt` 中分开列出；
3. 优先复制上游 `license_file` 指向的文件，并识别 `LICENCE` / `COPYING` / `COPYRIGHT` / `NOTICE` / `UNLICENSE` 等文件名（已覆盖 `plist` 的 `LICENCE`、`zopfli` 的 `COPYING`）；正文复制到 `licenses\crates\<crate>-<version>\`；
4. **无法追溯即阻断发行**：随包 crate 若 checkout 里没有任何许可证正文、且 `license` 字段缺失/未知，构建直接失败；
5. 生成 `licenses\crates\CARGO-DEPENDENCIES.txt` 清单，分 `[shipped]` / `[declared-only]` / `[build-only]` 三节；只有 SPDX 声明、checkout 无正文的 crate 进入 `[declared-only]` 并逐条注明「正文未随包、按 crates.io 对应版本许可证页核对」，不得计为已随包正文。

因此**随包许可证正文与版权行来自本机构建实际使用的源码目录**，不以上游链接代替。构建时任何随包 crate 的源码目录缺失都会导致发布失败（见 `installer/build_release.ps1`）。

## 5. 其他说明

- WebView2 Runtime 由 Microsoft Windows 提供，不随本安装包分发。
- 本文件与 `licenses\` 目录会随安装包放入安装目录；开始菜单的「使用说明」快捷方式打开同目录的 `README.txt`，其中也指向本文件。
- 如果你重新分发本软件或其中的第三方组件，请同时遵守上述各组件的许可证条款。
