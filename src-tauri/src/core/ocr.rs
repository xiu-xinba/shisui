//! PP-OCRv4 截图识别：DB 文本检测 + SVTR/CRNN 识别（ONNX Runtime）。
//! 输出文本行（含 bbox），并解析成持仓候选行。
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use image::RgbImage;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;

use crate::core::store::Holding;

// ---- 检测参数 ----
const DET_LIMIT_SIDE: u32 = 960;
const DET_THRESHOLD: f32 = 0.3;
const DET_BOX_THRESHOLD: f32 = 0.5;
const UNCLIP_RATIO: f32 = 1.5;
const DET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DET_STD: [f32; 3] = [0.229, 0.224, 0.225];
// ---- 识别参数 ----
const REC_HEIGHT: u32 = 48;
const REC_MAX_WIDTH: u32 = 320;

#[derive(Clone, Debug, Serialize)]
pub struct OcrLine {
    pub text: String,
    pub score: f32,
    pub bbox: [f32; 4], // x0,y0,x1,y1（原图坐标）
}

pub struct OcrEngine {
    _env: Environment,
    det: Session,
    rec: Session,
    keys: Vec<String>,
}

/// 进程级 ORT 环境：ONNX Runtime 2.x 每进程只允许 build 一次，必须缓存复用。
static OCR_ENV: OnceLock<Environment> = OnceLock::new();
/// 串行化环境创建，并发首次调用（如双击）不会重复 build。
static OCR_INIT: Mutex<()> = Mutex::new(());
/// 进程级引擎缓存：环境只建一次，Session/字典加载失败时保持 None，允许下次重试。
static OCR_ENGINE: OnceLock<Mutex<Option<OcrEngine>>> = OnceLock::new();

/// 取进程内唯一的 ORT 环境：只有首次调用会 build，失败不写入缓存，修复资源后可重试。
fn ocr_env() -> Result<&'static Environment> {
    if let Some(env) = OCR_ENV.get() {
        return Ok(env);
    }
    // 锁顺序固定为 OCR_ENGINE -> OCR_INIT（ocr_env 不再获取 OCR_ENGINE），不会死锁。
    let _guard = OCR_INIT
        .lock()
        .map_err(|_| anyhow!("OCR 初始化锁已损坏（先前的初始化线程异常退出），请重启软件后重试"))?;
    // 双重检查：等锁期间可能已被其他线程建好。
    if let Some(env) = OCR_ENV.get() {
        return Ok(env);
    }
    let dll = assets_dir().join("onnxruntime.dll");
    if !dll.exists() {
        return Err(anyhow!("OCR 资源缺失：{}", dll.display()));
    }
    // init_from 内部用 OnceLock 幂等加载动态库；build 每进程只能成功一次，因此只在这里执行。
    let env = ort::init_from(dll.to_string_lossy().to_string())
        .map_err(|e| anyhow!("加载 onnxruntime.dll 失败：{e}"))?
        .build()
        .map_err(|e| anyhow!("创建 ORT 环境失败：{e}"))?;
    let _ = OCR_ENV.set(env);
    OCR_ENV
        .get()
        .ok_or_else(|| anyhow!("创建 ORT 环境失败：环境未写入缓存"))
}

impl OcrEngine {
    /// 只加载 det/rec Session 与字典，不创建 ORT 环境（环境由进程级缓存提供）。
    pub fn load_with_env(assets_dir: &Path, env: &Environment) -> Result<Self> {
        let det_path = assets_dir.join("ch_PP-OCRv4_det_infer.onnx");
        let rec_path = assets_dir.join("ch_PP-OCRv4_rec_infer.onnx");
        let keys_path = assets_dir.join("ppocr_keys_v1.txt");
        for p in [&det_path, &rec_path, &keys_path] {
            if !p.exists() {
                return Err(anyhow!("OCR 资源缺失：{}", p.display()));
            }
        }
        let det = Session::builder(env)?
            .commit_from_file(det_path.to_string_lossy().to_string())
            .map_err(|e| anyhow!("加载检测模型失败：{e}"))?;
        let rec = Session::builder(env)?
            .commit_from_file(rec_path.to_string_lossy().to_string())
            .map_err(|e| anyhow!("加载识别模型失败：{e}"))?;
        let keys_text = std::fs::read_to_string(&keys_path).context("读取字典失败")?;
        let keys: Vec<String> = keys_text
            .lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect();
        Ok(Self {
            _env: env.clone(),
            det,
            rec,
            keys,
        })
    }

    pub fn recognize(&mut self, image_path: &str) -> Result<Vec<OcrLine>> {
        let img = image::open(image_path)
            .with_context(|| format!("无法读取图片：{image_path}"))?
            .to_rgb8();
        self.recognize_image(&img)
    }

    pub fn recognize_image(&mut self, img: &RgbImage) -> Result<Vec<OcrLine>> {
        let boxes = self.detect(img)?;
        let mut lines = Vec::new();
        for (bbox, det_score) in boxes {
            let (text, score) = self.recognize_crop(img, bbox)?;
            if !text.trim().is_empty() {
                lines.push(OcrLine {
                    text,
                    score: score.min(det_score),
                    bbox,
                });
            }
        }
        sort_reading_order(&mut lines);
        Ok(lines)
    }

    // ---------- 检测 ----------
    fn detect(&mut self, img: &RgbImage) -> Result<Vec<([f32; 4], f32)>> {
        let (ow, oh) = img.dimensions();
        let scale = (DET_LIMIT_SIDE as f32 / ow.max(oh) as f32).min(1.0);
        let tw = round32((ow as f32 * scale) as u32);
        let th = round32((oh as f32 * scale) as u32);
        let resized = image::imageops::resize(
            img,
            tw,
            th,
            image::imageops::FilterType::Triangle,
        );
        let mut data = vec![0f32; 3 * (tw * th) as usize];
        let plane = (tw * th) as usize;
        for (i, px) in resized.pixels().enumerate() {
            // PaddleOCR 以 BGR 顺序输入
            let (r, g, b) = (px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0);
            data[i] = (b - DET_MEAN[0]) / DET_STD[0];
            data[plane + i] = (g - DET_MEAN[1]) / DET_STD[1];
            data[2 * plane + i] = (r - DET_MEAN[2]) / DET_STD[2];
        }
        let tensor = Tensor::from_array((vec![1i64, 3, th as i64, tw as i64], data))?;
        let outputs = self
            .det
            .run(ort::inputs![tensor])
            .map_err(|e| anyhow!("检测推理失败：{e}"))?;
        let (shape, probs) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| anyhow!("读取检测输出失败：{e}"))?;
        let dims: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
        if dims.len() != 4 {
            return Err(anyhow!("检测输出维度异常：{dims:?}"));
        }
        let (ph, pw) = (dims[2], dims[3]);
        let mask: Vec<bool> = probs.iter().map(|&p| p > DET_THRESHOLD).collect();

        // 连通域 → 包围盒
        let mut boxes = Vec::new();
        let mut labels = vec![0u32; ph * pw];
        let mut next_label = 1u32;
        let mut stack = Vec::new();
        for start in 0..ph * pw {
            if !mask[start] || labels[start] != 0 {
                continue;
            }
            let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
            let mut area = 0usize;
            let mut score_sum = 0f32;
            stack.push(start);
            labels[start] = next_label;
            while let Some(idx) = stack.pop() {
                let y = idx / pw;
                let x = idx % pw;
                area += 1;
                score_sum += probs[idx];
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
                for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as i64 + dx;
                    let ny = y as i64 + dy;
                    if nx < 0 || ny < 0 || nx >= pw as i64 || ny >= ph as i64 {
                        continue;
                    }
                    let nidx = ny as usize * pw + nx as usize;
                    if mask[nidx] && labels[nidx] == 0 {
                        labels[nidx] = next_label;
                        stack.push(nidx);
                    }
                }
            }
            next_label += 1;
            if area < 4 {
                continue;
            }
            let score = score_sum / area as f32;
            if score < DET_BOX_THRESHOLD {
                continue;
            }
            // unclip 扩张
            let bw = (x1 - x0 + 1) as f32;
            let bh = (y1 - y0 + 1) as f32;
            let offset = UNCLIP_RATIO * (bw * bh) / (2.0 * (bw + bh)).max(1.0);
            let sx = ow as f32 / pw as f32;
            let sy = oh as f32 / ph as f32;
            let bx0 = ((x0 as f32 - offset) * sx).max(0.0);
            let by0 = ((y0 as f32 - offset) * sy).max(0.0);
            let bx1 = (((x1 + 1) as f32 + offset) * sx).min(ow as f32);
            let by1 = (((y1 + 1) as f32 + offset) * sy).min(oh as f32);
            if bx1 - bx0 < 6.0 || by1 - by0 < 6.0 {
                continue;
            }
            boxes.push(([bx0, by0, bx1, by1], score));
        }
        Ok(boxes)
    }

    // ---------- 识别 ----------
    fn recognize_crop(&mut self, img: &RgbImage, bbox: [f32; 4]) -> Result<(String, f32)> {
        let (ow, oh) = img.dimensions();
        let x0 = (bbox[0].floor().max(0.0) as u32).min(ow.saturating_sub(1));
        let y0 = (bbox[1].floor().max(0.0) as u32).min(oh.saturating_sub(1));
        let x1 = (bbox[2].ceil() as u32).min(ow);
        let y1 = (bbox[3].ceil() as u32).min(oh);
        if x1 <= x0 || y1 <= y0 {
            return Ok((String::new(), 0.0));
        }
        let crop = image::imageops::crop_imm(img, x0, y0, x1 - x0, y1 - y0).to_image();
        let (cw, ch) = crop.dimensions();
        let ratio = REC_HEIGHT as f32 / ch.max(1) as f32;
        let rw = ((cw as f32 * ratio).round() as u32).clamp(16, REC_MAX_WIDTH);
        let resized = image::imageops::resize(
            &crop,
            rw,
            REC_HEIGHT,
            image::imageops::FilterType::Triangle,
        );
        // pad 到固定宽度
        let mut data = vec![0f32; 3 * (REC_HEIGHT * REC_MAX_WIDTH) as usize];
        let plane = (REC_HEIGHT * REC_MAX_WIDTH) as usize;
        for y in 0..REC_HEIGHT {
            for x in 0..REC_MAX_WIDTH {
                let i = (y * REC_MAX_WIDTH + x) as usize;
                if x < rw {
                    let px = resized.get_pixel(x, y);
                    let (r, g, b) =
                        (px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0);
                    data[i] = (b - 0.5) / 0.5;
                    data[plane + i] = (g - 0.5) / 0.5;
                    data[2 * plane + i] = (r - 0.5) / 0.5;
                }
            }
        }
        let tensor = Tensor::from_array((
            vec![1i64, 3, REC_HEIGHT as i64, REC_MAX_WIDTH as i64],
            data,
        ))?;
        let outputs = self
            .rec
            .run(ort::inputs![tensor])
            .map_err(|e| anyhow!("识别推理失败：{e}"))?;
        let (shape, logits) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| anyhow!("读取识别输出失败：{e}"))?;
        let dims: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
        if dims.len() != 3 {
            return Err(anyhow!("识别输出维度异常：{dims:?}"));
        }
        let (t_len, classes) = (dims[1], dims[2]);
        let mut text = String::new();
        let mut prev = 0usize;
        let mut conf_sum = 0f32;
        let mut conf_n = 0usize;
        for t in 0..t_len {
            let row = &logits[t * classes..(t + 1) * classes];
            // softmax 取 argmax
            let max = row.iter().cloned().fold(f32::MIN, f32::max);
            let mut sum = 0f32;
            for v in row {
                sum += (v - max).exp();
            }
            let mut best = 0usize;
            let mut best_v = f32::MIN;
            for (i, &v) in row.iter().enumerate() {
                if v > best_v {
                    best_v = v;
                    best = i;
                }
            }
            // PP-OCRv4 导出模型输出已含 softmax（值域 0..1）；否则做 softmax
            let prob = if max <= 1.0 {
                best_v
            } else {
                (best_v - max).exp() / sum
            };
            if best != 0 && best != prev {
                let ch = if best - 1 < self.keys.len() {
                    self.keys[best - 1].clone()
                } else {
                    " ".to_string()
                };
                text.push_str(&ch);
                conf_sum += prob;
                conf_n += 1;
            }
            prev = best;
        }
        let conf = if conf_n > 0 { conf_sum / conf_n as f32 } else { 0.0 };
        Ok((text.trim().to_string(), conf))
    }
}

/// 复用进程级引擎执行 OCR：首次调用加载 Session，之后直接复用；加载失败不缓存，下次可重试。
///
/// 锁粒度：识别全过程独占引擎（[Session] 的 `run` 需要 `&mut self`），并发请求排队而不是重复初始化。
pub fn with_ocr_engine<T>(f: impl FnOnce(&mut OcrEngine) -> Result<T>) -> Result<T> {
    let cell = OCR_ENGINE.get_or_init(|| Mutex::new(None));
    let mut guard = cell
        .lock()
        .map_err(|_| anyhow!("OCR 引擎锁已损坏（先前的识别线程异常退出），请重启软件后重试"))?;
    if guard.is_none() {
        let env = ocr_env()?;
        let engine = OcrEngine::load_with_env(&assets_dir(), env)
            .map_err(|e| anyhow!("OCR 引擎加载失败：{e:#}"))?;
        *guard = Some(engine);
    }
    let engine = guard
        .as_mut()
        .ok_or_else(|| anyhow!("OCR 引擎加载失败：引擎未就绪"))?;
    f(engine)
}

fn round32(v: u32) -> u32 {
    let r = ((v as f32 / 32.0).round() as u32) * 32;
    r.max(32)
}

/// 按阅读顺序排序：先按行（y 中心聚类），行内按 x。
fn sort_reading_order(lines: &mut [OcrLine]) {
    lines.sort_by(|a, b| {
        let ay = (a.bbox[1] + a.bbox[3]) / 2.0;
        let by = (b.bbox[1] + b.bbox[3]) / 2.0;
        let ah = a.bbox[3] - a.bbox[1];
        let bh = b.bbox[3] - b.bbox[1];
        let tol = (ah.min(bh) * 0.6).max(6.0);
        if (ay - by).abs() <= tol {
            a.bbox[0].partial_cmp(&b.bbox[0]).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            ay.partial_cmp(&by).unwrap_or(std::cmp::Ordering::Equal)
        }
    });
}

/// 从 OCR 行解析持仓候选（用户可在预览里修正）。
pub fn parse_holdings(lines: &[OcrLine]) -> Vec<Holding> {
    // 按行聚类
    let mut rows: Vec<Vec<&OcrLine>> = Vec::new();
    for line in lines {
        let yc = (line.bbox[1] + line.bbox[3]) / 2.0;
        let h = line.bbox[3] - line.bbox[1];
        let mut placed = false;
        for row in rows.iter_mut() {
            let ry: f32 = row
                .iter()
                .map(|l| (l.bbox[1] + l.bbox[3]) / 2.0)
                .sum::<f32>()
                / row.len() as f32;
            let rh: f32 = row.iter().map(|l| l.bbox[3] - l.bbox[1]).sum::<f32>()
                / row.len() as f32;
            if (yc - ry).abs() <= (h.min(rh) * 0.7).max(6.0) {
                row.push(line);
                placed = true;
                break;
            }
        }
        if !placed {
            rows.push(vec![line]);
        }
    }
    let mut out = Vec::new();
    for mut row in rows {
        row.sort_by(|a, b| a.bbox[0].partial_cmp(&b.bbox[0]).unwrap_or(std::cmp::Ordering::Equal));
        let texts: Vec<String> = row.iter().map(|l| l.text.trim().to_string()).collect();
        if let Some(holding) = parse_row(&texts) {
            out.push(holding);
        }
    }
    out
}

fn parse_row(texts: &[String]) -> Option<Holding> {
    let mut code = String::new();
    let mut name_parts: Vec<String> = Vec::new();
    let mut numbers: Vec<f64> = Vec::new();
    for t in texts {
        for token in t.split_whitespace() {
            let cleaned = token.replace(',', "");
            let numeric = cleaned
                .trim_end_matches('%')
                .parse::<f64>()
                .ok();
            if token.len() == 6 && token.chars().all(|c| c.is_ascii_digit()) && code.is_empty() {
                code = token.to_string();
            } else if let Some(v) = numeric {
                numbers.push(v);
            } else if !token.is_empty() {
                name_parts.push(token.to_string());
            }
        }
    }
    if code.is_empty() {
        return None;
    }
    // 成本价：第一个带小数且合理的数，允许摊薄成本为负；份额：第一个 ≥ 10 的整数
    let cost = numbers
        .iter()
        .cloned()
        .find(|v| {
            v.is_finite()
                && v.fract().abs() > 1e-9
                && v.abs() > 1e-9
                && v.abs() < 10_000.0
        })
        .unwrap_or(0.0);
    let shares = numbers
        .iter()
        .cloned()
        .find(|v| v.fract().abs() < 1e-9 && *v >= 10.0)
        .unwrap_or(0.0);
    Some(Holding {
        code,
        name: name_parts.join(" "),
        cost,
        shares,
        ..Default::default()
    })
}

/// 资源目录：优先 exe 同级 assets/ocr，其次源码目录。
pub fn assets_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("assets").join("ocr");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("assets")
        .join("ocr")
}
#[cfg(test)]
mod tests {
    use super::*;

    const REQUIRED_ASSETS: [&str; 4] = [
        "onnxruntime.dll",
        "ch_PP-OCRv4_det_infer.onnx",
        "ch_PP-OCRv4_rec_infer.onnx",
        "ppocr_keys_v1.txt",
    ];

    #[test]
    fn ocr_row_parses_negative_cost() {
        let texts = vec![
            "510300".to_string(),
            "沪深300ETF".to_string(),
            "1000".to_string(),
            "-1.250".to_string(),
        ];
        let holding = parse_row(&texts).expect("OCR 行应可解析");
        assert_eq!(holding.code, "510300");
        assert_eq!(holding.shares, 1000.0);
        assert_eq!(holding.cost, -1.25);
    }

    #[test]
    fn ocr_row_parses_single_line_with_multiple_cells() {
        let texts = vec!["510300 沪深300ETF 1000 3.900".to_string()];
        let holding = parse_row(&texts).expect("OCR 行应可解析");
        assert_eq!(holding.code, "510300");
        assert_eq!(holding.name, "沪深300ETF");
        assert_eq!(holding.shares, 1000.0);
        assert_eq!(holding.cost, 3.9);
    }

    /// 连续两次走缓存入口都必须成功；修复前第二次会因 “only one environment is allowed per process” 失败。
    #[test]
    fn ocr_engine_can_be_reused_in_one_process() {
        let assets = assets_dir();
        if let Some(missing) = REQUIRED_ASSETS.iter().find(|n| !assets.join(n).exists()) {
            eprintln!(
                "跳过：缺少 {}（{}），跳过 OCR 缓存复用测试",
                missing,
                assets.display()
            );
            return;
        }
        for round in 1..=2 {
            if let Err(e) = with_ocr_engine(|_engine| Ok(())) {
                panic!("第 {round} 次调用缓存入口失败：{e:#}");
            }
        }
        // 环境自始至终只有一个实例：两次取到的应是同一地址。
        match (ocr_env(), ocr_env()) {
            (Ok(a), Ok(b)) => assert!(
                std::ptr::eq(a, b),
                "OCR 环境被重复创建：{a:p} != {b:p}"
            ),
            (Err(e), _) | (_, Err(e)) => panic!("OCR 环境缓存失败：{e:#}"),
        }
    }

    /// 多个线程同时首次调用也必须只创建一个环境（模拟用户双击）。
    #[test]
    fn ocr_init_is_safe_under_concurrency() {
        let assets = assets_dir();
        if let Some(missing) = REQUIRED_ASSETS.iter().find(|n| !assets.join(n).exists()) {
            eprintln!(
                "跳过：缺少 {}（{}），跳过 OCR 并发初始化测试",
                missing,
                assets.display()
            );
            return;
        }
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        with_ocr_engine(|_engine| Ok(())).map_err(|e| format!("{e:#}"))
                    })
                })
                .collect();
            for (i, handle) in handles.into_iter().enumerate() {
                match handle.join() {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => panic!("第 {} 个并发调用失败：{e}", i + 1),
                    Err(_) => panic!("第 {} 个并发测试线程异常退出", i + 1),
                }
            }
        });
    }
}

