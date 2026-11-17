# 第三方组件与许可证声明

拾穗桌面版（以下简称“本软件”）在安装包中分发下列第三方组件。项目根目录没有单独的 LICENSE 文件；本文件只列明随包分发的第三方组件及其许可证，不改变各组件原有的授权条件。

## 1. PaddleOCR / PP-OCRv4 模型

| 项目 | 内容 |
| --- | --- |
| 组件 | PaddleOCR PP-OCRv4 检测/识别模型与字典 |
| 随包文件 | `assets/ocr/ch_PP-OCRv4_det_infer.onnx`、`assets/ocr/ch_PP-OCRv4_rec_infer.onnx`、`assets/ocr/ppocr_keys_v1.txt` |
| 许可证 | Apache License 2.0 |
| 版权归属 | Copyright (c) 2020 PaddlePaddle Authors / Baidu |
| 上游项目 | https://github.com/PaddlePaddle/PaddleOCR |
| 许可证文本 | https://github.com/PaddlePaddle/PaddleOCR/blob/main/LICENSE |
| 说明 | 模型与字典来自 PaddleOCR 上游；本软件仅调用其推理输出，未修改模型权重。 |

## 2. ONNX Runtime

| 项目 | 内容 |
| --- | --- |
| 组件 | ONNX Runtime 动态库 |
| 随包文件 | `assets/ocr/onnxruntime.dll` |
| 许可证 | MIT License |
| 版权归属 | Copyright (c) Microsoft Corporation |
| 上游项目 | https://github.com/microsoft/onnxruntime |
| 许可证文本 | https://github.com/microsoft/onnxruntime/blob/main/LICENSE |
| 说明 | 通过 ORT 的 `load-dynamic` 方式加载，随安装包分发。 |

## 3. Apache ECharts

| 项目 | 内容 |
| --- | --- |
| 组件 | Apache ECharts 前端图表库 |
| 随包文件 | `src/vendor/echarts.min.js`（编译进 Tauri 前端资源） |
| 许可证 | Apache License 2.0 |
| 版权归属 | Copyright The Apache Software Foundation |
| 上游项目 | https://github.com/apache/echarts |
| 许可证文本 | https://github.com/apache/echarts/blob/master/LICENSE |
| 说明 | 文件头保留了 Apache 许可证声明；上游 NOTICE 信息见其仓库。 |

## 4. Rust / Cargo 依赖

本软件由 Rust 构建，运行时/构建时使用多个 crate。完整依赖图、锁定版本和许可证元数据以项目内的 `src-tauri/Cargo.lock` 为准，可用以下命令查看：

```powershell
cd src-tauri
cargo metadata --offline --format-version 1
cargo tree --offline
```

当前 `Cargo.lock` 中主要直接依赖的许可证如下（以 `cargo metadata` 输出为准）：

| crate | 版本 | 许可证 |
| --- | --- | --- |
| tauri | 2.12.5 | Apache-2.0 OR MIT |
| tauri-build | 2.7.4 | Apache-2.0 OR MIT |
| tauri-plugin-dialog | 2.8.4 | Apache-2.0 OR MIT |
| tauri-plugin-single-instance | 2.5.5 | Apache-2.0 OR MIT |
| chrono | 0.4.45 | MIT OR Apache-2.0 |
| serde | 1.0.229 | MIT OR Apache-2.0 |
| serde_json | 1.0.154 | MIT OR Apache-2.0 |
| sha2 | 0.10.9 | MIT OR Apache-2.0 |
| ring | 0.17.14 | Apache-2.0 AND ISC |
| anyhow | 1.0.104 | MIT OR Apache-2.0 |
| ureq | 2.12.1 | MIT OR Apache-2.0 |
| encoding_rs | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause |
| image | 0.25.10 | MIT OR Apache-2.0 |
| ort | 2.0.0-rc.15 | MIT OR Apache-2.0 |
| calamine | 0.38.0 | MIT |

这些 crate 的完整许可证文本随各 crate 源码分发，也可从 crates.io 或对应的 Cargo registry 获取。本文件不逐字复制全部许可证正文。

## 5. 其他说明

- WebView2 Runtime 由 Microsoft Windows 提供，不随本安装包分发。
- 本文件会随安装包放到安装目录；开始菜单的「使用说明」快捷方式打开同目录的 `README.txt`，其中也指向本文件。
- 如果你重新分发本软件或其中的第三方组件，请同时遵守上述各组件的许可证条款。
