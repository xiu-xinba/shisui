# 第三方组件与许可证声明

拾穗桌面版（以下简称“本软件”）在安装包中分发下列第三方组件。项目根目录没有单独的 LICENSE 文件；本文件只列明随包分发的第三方组件及其许可证，不改变各组件原有的授权条件。

**随包提供的许可证资料**（安装目录 `licenses\`，构建时由 `installer/build_release.ps1` 校验齐全）：

- `licenses\APACHE-2.0.txt` —— Apache License 2.0 完整正文（PaddleOCR 模型、ECharts 及多个 Rust crate 使用）
- `licenses\MIT.txt` —— MIT License 完整正文
- `licenses\BSD-3-Clause.txt` —— BSD 3-Clause 完整正文（来源：opensource.org 官方文本）
- `licenses\MPL-2.0.txt`、`licenses\Zlib.txt` —— 对应许可证完整正文
- `licenses\ONNX-Runtime-LICENSE.txt` —— ONNX Runtime 的 MIT 许可证（版权 Copyright (c) Microsoft Corporation）
- `licenses\ONNX-Runtime-ThirdPartyNotices.txt` —— ONNX Runtime 官方第三方声明（含其依赖的来源与许可信息）
- `licenses\ECharts-NOTICE.txt` —— Apache ECharts 的 NOTICE（Copyright 2017-2026 The Apache Software Foundation）
- `licenses\crates\<crate>-<version>\` —— 随包进入产物的每个 Rust crate 的 LICENSE / COPYRIGHT / NOTICE 原文副本（构建时从 crates.io registry checkout 复制，与本机实际构建所用版本一一对应）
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

## 3. Apache ECharts

| 项目 | 内容 |
| --- | --- |
| 组件 | Apache ECharts 前端图表库 |
| 随包文件 | `src/vendor/echarts.min.js`（编译进 Tauri 前端资源） |
| 许可证 | Apache License 2.0（正文见 `licenses\APACHE-2.0.txt`） |
| 适用 NOTICE | `licenses\ECharts-NOTICE.txt` |
| 版权归属 | Copyright 2017-2026 The Apache Software Foundation |
| 上游项目 | https://github.com/apache/echarts |
| 说明 | 文件头保留了 Apache 许可证声明。 |

## 4. Rust / Cargo 依赖

本软件由 Rust 构建，实际进入产物的 crate 由 `src-tauri/Cargo.lock` 锁定。构建时脚本会：

1. 用 `cargo metadata --format-version 1` 枚举进入 resolve 图的每个 crate；
2. 把每个 crate 在本机 registry checkout 目录中的 `LICENSE*` / `COPYRIGHT*` / `NOTICE*` 原文复制到 `licenses\crates\<crate>-<version>\`；
3. 生成 `licenses\crates\CARGO-DEPENDENCIES.txt` 清单（名称、版本、许可证声明；checkout 缺 LICENSE 文件的 crate 会在清单中注明）。

因此**随包许可证正文与版权行来自本机构建实际使用的源码目录**，不以上游链接代替。构建时任何 crate 的源码目录缺失都会导致发布失败（见 `installer/build_release.ps1`）。

## 5. 其他说明

- WebView2 Runtime 由 Microsoft Windows 提供，不随本安装包分发。
- 本文件与 `licenses\` 目录会随安装包放入安装目录；开始菜单的「使用说明」快捷方式打开同目录的 `README.txt`，其中也指向本文件。
- 如果你重新分发本软件或其中的第三方组件，请同时遵守上述各组件的许可证条款。
