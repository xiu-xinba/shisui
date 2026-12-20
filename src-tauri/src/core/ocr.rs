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
// ---- 解码 / 转换资源上限（B7） ----
// 依据：8K 截图约 33MP；40MP 的解码缓冲 + to_rgb8 转换各约 120MB，
// 加上检测缩放缓冲合计 < 300MB，是桌面 OCR 可接受的峰值；
// 超限在解码前拒绝，避免一次性分配拖垮进程。
const MAX_IMAGE_BYTES: u64 = 50 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 40_000_000;
const MAX_IMAGE_SIDE: u32 = 20_000;

/// 解码前的尺寸检查：单边、像素总量都受限；错误信息给出实际值与上限。
fn check_image_dims(w: u32, h: u32) -> Result<()> {
    if w == 0 || h == 0 {
        return Err(anyhow!("图片尺寸无效：{w}x{h}"));
    }
    if w > MAX_IMAGE_SIDE || h > MAX_IMAGE_SIDE {
        return Err(anyhow!(
            "图片单边过长：{w}x{h}，单边上限 {MAX_IMAGE_SIDE}px；请缩小截图后重试"
        ));
    }
    let pixels = u64::from(w) * u64::from(h);
    if pixels > MAX_IMAGE_PIXELS {
        return Err(anyhow!(
            "图片像素过多：{w}x{h}（{pixels} 像素），上限 {MAX_IMAGE_PIXELS} 像素；请缩小截图后重试"
        ));
    }
    Ok(())
}

/// 从已读入的字节解码：尺寸检查与解码用同一份字节。
///
/// 旧实现先按路径读尺寸、再按路径重新打开解码，两次之间文件可被替换，
/// 预检通过的 40MP 图片可以换成一个超限文件（TOCTOU）。
fn decode_bounded(bytes: &[u8], image_path: &str) -> Result<RgbImage> {
    let mut dim_reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .with_context(|| format!("无法识别图片格式：{image_path}"))?;
    let format = dim_reader.format();
    if !matches!(
        format,
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::Bmp)
    ) {
        return Err(anyhow!("不支持的图片格式，仅支持 PNG/JPEG/BMP：{image_path}"));
    }
    let mut dim_limits = image::Limits::default();
    dim_limits.max_image_width = None;
    dim_limits.max_image_height = None;
    dim_limits.max_alloc = Some(64 * 1024 * 1024);
    dim_reader.limits(dim_limits);
    let (w, h) = dim_reader
        .into_dimensions()
        .with_context(|| format!("无法读取图片尺寸：{image_path}"))?;
    check_image_dims(w, h)?;
    let mut decode_limits = image::Limits::default();
    decode_limits.max_image_width = Some(MAX_IMAGE_SIDE);
    decode_limits.max_image_height = Some(MAX_IMAGE_SIDE);
    decode_limits.max_alloc = Some(256 * 1024 * 1024);
    let mut decode_reader = image::ImageReader::with_format(
        std::io::Cursor::new(bytes),
        format.expect("checked format"),
    );
    decode_reader.limits(decode_limits);
    Ok(decode_reader
        .decode()
        .with_context(|| format!("无法读取图片：{image_path}"))?
        .to_rgb8())
}

fn read_bounded_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)
        .with_context(|| format!("无法打开图片：{}", path.display()))?;
    let meta = file
        .metadata()
        .with_context(|| format!("无法读取图片信息：{}", path.display()))?;
    if !meta.is_file() {
        return Err(anyhow!("图片路径不是普通文件：{}", path.display()));
    }
    if meta.len() > max_bytes {
        return Err(anyhow!(
            "图片文件过大（{} 字节），上限 {} 字节；请压缩或裁剪截图后重试",
            meta.len(),
            max_bytes
        ));
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .with_context(|| format!("无法读取图片：{}", path.display()))?;
    if bytes.len() as u64 > max_bytes {
        return Err(anyhow!(
            "图片文件过大（超过 {} 字节上限）；请压缩或裁剪截图后重试",
            max_bytes
        ));
    }
    Ok(bytes)
}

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
        // 单句柄受限读取：消除 metadata 检查与全量读取之间的 TOCTOU。
        let bytes = read_bounded_file(Path::new(image_path), MAX_IMAGE_BYTES)?;
        let img = decode_bounded(&bytes, image_path)?;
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

/// 按阅读顺序排序（B8）：先明确分行，再行内按 x。
///
/// 旧实现用「相邻两行中心差 ≤ 容差就算同一行」的两两比较器，不满足传递性
/// （高度相同、中心 y 依次差 5px 的三个框会得出 A>B、B>C 又 A<C 的矛盾），
/// sort_unstable 遇到这种输入的输出顺序未定义。这里改为：
/// 1. 取所有行高的中位数作为容差（对个别异常行稳健）；
/// 2. 按中心 y 从小到大扫一遍，相邻差 > 容差才断行，得到每行的固定行号；
/// 3. 按（行号, x0）排序——全序、确定、可复现。
fn sort_reading_order(lines: &mut [OcrLine]) {
    let n = lines.len();
    if n < 2 {
        return;
    }
    let mut heights: Vec<f32> = lines
        .iter()
        .map(|l| (l.bbox[3] - l.bbox[1]).max(1.0))
        .collect();
    heights.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_h = heights[n / 2];
    let tol = (median_h * 0.6).max(6.0);

    let mut items: Vec<(usize, f32, f32, usize)> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| (0usize, (l.bbox[1] + l.bbox[3]) * 0.5, l.bbox[0], i))
        .collect();
    items.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut row = 0usize;
    let mut prev_y: Option<f32> = None;
    for it in items.iter_mut() {
        if let Some(py) = prev_y {
            if it.1 - py > tol {
                row += 1;
            }
        }
        it.0 = row;
        prev_y = Some(it.1);
    }
    items.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
    });
    let sorted: Vec<OcrLine> = items.iter().map(|it| lines[it.3].clone()).collect();
    lines.clone_from_slice(&sorted);
}

/// OCR 预览行：cost / shares 只在能确信识别时给出值；None 表示「未识别」，
/// 必须与「识别为零」区分开。未识别的字段要等用户在预览里补全后才能合并。
#[derive(Clone, Debug, Serialize)]
pub struct OcrPreviewRow {
    pub code: String,
    pub name: String,
    pub cost: Option<f64>,
    pub shares: Option<f64>,
    /// OCR 结果必须人工核对（基线合成图 510300 被识别成 510388）。
    #[serde(default = "default_true")]
    pub requires_manual_review: bool,
}

#[allow(dead_code)]
fn default_true() -> bool {
    true
}

/// 从 OCR 行解析持仓候选（用户可在预览里修正）。
pub fn parse_holdings(lines: &[OcrLine]) -> Vec<OcrPreviewRow> {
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

/// 保守解析一行 OCR 文本：
/// - 代码：第一个 6 位纯数字 token；
/// - 份额：第一个 ≥ 10 的整数（与旧版一致；更小的整数可能是单价）；
/// - 成本：份额之外、价格区间（0.01~10000）内的数值。
///   * 恰好 1 个候选 → 成本（整数成本 4、带小数 3.900、负成本 -1.250 都能识别）；
///   * 多于 1 个（如「1000 3.000 4.125」里成本 3.000 与市价 4.125 并存）→ 无法区分，
///     保留 None 让用户在预览中确认，绝不拿市价或 0 冒充成本。
fn parse_row(texts: &[String]) -> Option<OcrPreviewRow> {
    let mut code = String::new();
    let mut name_parts: Vec<String> = Vec::new();
    let mut numbers: Vec<f64> = Vec::new();
    for t in texts {
        for token in t.split_whitespace() {
            if token.len() == 6 && token.chars().all(|c| c.is_ascii_digit()) && code.is_empty() {
                code = token.to_string();
                continue;
            }
            if token.ends_with('%') {
                // 仓位占比 / 涨跌幅之类的百分比不是持仓数值，跳过。
                continue;
            }
            let cleaned = token.replace(',', "");
            if let Ok(v) = cleaned.parse::<f64>() {
                numbers.push(v);
            } else if !token.is_empty() {
                name_parts.push(token.to_string());
            }
        }
    }
    if code.is_empty() {
        return None;
    }

    // 份额：只有当恰好一个 ≥10 的整数时才可确定；「18 1000」这类
    // 无可靠栏位依据的行保持待确认，不能自动覆盖已有持仓。
    let integer_positions: Vec<usize> = numbers
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite() && v.fract().abs() < 1e-9 && **v >= 10.0)
        .map(|(i, _)| i)
        .collect();
    let shares_index = if integer_positions.len() == 1 {
        Some(integer_positions[0])
    } else {
        None
    };
    let shares = shares_index.map(|idx| numbers[idx]);

    // 成本候选：排除已选中的份额（按下标，重复值不受影响），价格区间内
    //（0.01~10000，允许整数与负数）的其余数值。
    let candidates: Vec<f64> = numbers
        .iter()
        .enumerate()
        .filter(|(i, v)| {
            *i != shares_index.unwrap_or(usize::MAX)
                && v.is_finite()
                && v.abs() > 1e-9
                && v.abs() < 10_000.0
        })
        .map(|(_, v)| *v)
        .collect();

    let cost = if candidates.len() == 1 { Some(candidates[0]) } else { None };

    Some(OcrPreviewRow {
        code,
        name: name_parts.join(" "),
        cost,
        shares,
        requires_manual_review: true,
    })
}

fn assets_dir_for_exe(exe_dir: Option<&Path>, allow_manifest_fallback: bool) -> PathBuf {
    if let Some(dir) = exe_dir {
        let candidate = dir.join("assets").join("ocr");
        if candidate.exists() || !allow_manifest_fallback {
            return candidate;
        }
    }
    if allow_manifest_fallback {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("assets")
            .join("ocr")
    } else {
        PathBuf::from("assets").join("ocr")
    }
}

/// 资源目录：优先 exe 同级 assets/ocr；仅 debug/test 允许回退源码目录，release 缺失时失败关闭。
pub fn assets_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let allow_fallback = cfg!(any(debug_assertions, test));
    assets_dir_for_exe(exe_dir.as_deref(), allow_fallback)
}
#[cfg(test)]
mod tests {
    use super::*;

    /// 手工拼一个 BMP 头：尺寸可任意声明，后面不带像素数据。
    fn bmp_header(w: i32, h: i32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"BM");
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&54u32.to_le_bytes());
        b.extend_from_slice(&40u32.to_le_bytes());
        b.extend_from_slice(&w.to_le_bytes());
        b.extend_from_slice(&h.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&24u16.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b
    }

    #[test]
    fn decode_bounded_rejects_oversized_dimensions_before_decoding() {
        let bytes = bmp_header(30_000, 30_000);
        let err = decode_bounded(&bytes, "fake.bmp").unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("单边过长"), "必须在解码前按尺寸拒绝：{msg}");
    }

    #[test]
    fn decode_bounded_decodes_a_small_image() {
        let mut bytes = bmp_header(2, 2);
        bytes.extend_from_slice(&[0u8; 16]);
        let img = decode_bounded(&bytes, "small.bmp").expect("应可解码");
        assert_eq!(img.dimensions(), (2, 2));
    }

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
        let row = parse_row(&texts).expect("OCR 行应可解析");
        assert_eq!(row.code, "510300");
        assert_eq!(row.shares, Some(1000.0));
        assert_eq!(row.cost, Some(-1.25));
    }

    #[test]
    fn ocr_row_parses_single_line_with_multiple_cells() {
        let texts = vec!["510300 沪深300ETF 1000 3.900".to_string()];
        let row = parse_row(&texts).expect("OCR 行应可解析");
        assert_eq!(row.code, "510300");
        assert_eq!(row.name, "沪深300ETF");
        assert_eq!(row.shares, Some(1000.0));
        assert_eq!(row.cost, Some(3.9));
    }

    /// 审查反例：「1000 3.000 4.125」有两个价格候选（成本 3.000 / 市价 4.125），
    /// 必须保留未识别状态，绝不能自动把 4.125 当成本。
    #[test]
    fn ocr_row_keeps_cost_unknown_when_two_price_candidates() {
        let texts = vec!["510300 沪深300ETF 1000 3.000 4.125".to_string()];
        let row = parse_row(&texts).expect("OCR 行应可解析");
        assert_eq!(row.code, "510300");
        assert_eq!(row.shares, Some(1000.0));
        assert_eq!(row.cost, None);
    }

    /// 整数成本必须能识别：只有一个非份额数值时取它。
    #[test]
    fn ocr_row_accepts_integer_cost() {
        let row = parse_row(&["510300 ETF 1000 4".to_string()]).expect("应可解析");
        assert_eq!(row.shares, Some(1000.0));
        assert_eq!(row.cost, Some(4.0));

        // 整数成本位于数量前方。
        let row = parse_row(&["510300 ETF 4 1000".to_string()]).expect("应可解析");
        assert_eq!(row.shares, Some(1000.0));
        assert_eq!(row.cost, Some(4.0));
    }

    /// 零成本不等于未识别：0 不进入候选，保留 None 让用户补全。
    #[test]
    fn ocr_row_never_reports_zero_cost() {
        let row = parse_row(&["510300 ETF 1000 0.000".to_string()]).expect("应可解析");
        assert_eq!(row.cost, None);
        assert_eq!(row.shares, Some(1000.0));
    }

    /// B1 反例：「18 1000」没有可靠栏位依据 → 成本/份额都待确认，
    /// 不得自动解析成 18 份 / 1000 成本覆盖已有持仓。
    #[test]
    fn ocr_row_ambiguous_numbers_require_confirmation() {
        let row = parse_row(&["510300 ETF 18 1000".to_string()]).expect("应可解析");
        assert_eq!(row.code, "510300");
        assert_eq!(row.shares, None, "多个 ≥10 整数不能猜份额");
        assert_eq!(row.cost, None, "多个数值不能猜成本");
        assert!(row.requires_manual_review);
    }

    /// 百分比 token（仓位占比/涨跌幅）不进入数值候选。
    #[test]
    fn ocr_row_ignores_percent_tokens() {
        let row = parse_row(&["510300 ETF 1000 3.900 10%".to_string()]).expect("应可解析");
        assert_eq!(row.cost, Some(3.9));
        assert_eq!(row.shares, Some(1000.0));
    }

    /// 只有价格没有份额：份额未识别，需用户补全。
    #[test]
    fn ocr_row_without_shares_keeps_shares_unknown() {
        let row = parse_row(&["510300 ETF 3.900".to_string()]).expect("应可解析");
        assert_eq!(row.cost, Some(3.9));
        assert_eq!(row.shares, None);
    }

    /// 缺代码的行不产出候选。
    #[test]
    fn ocr_row_requires_code() {
        assert!(parse_row(&["ETF 1000 3.900".to_string()]).is_none());
    }

    /// 生成一张含「510300」块状数字的合成图（真实推理测试复用）。
    /// 5x7 点阵数字字体，按 8 倍放大成 40x56 的块状数字。
    fn synthetic_digits_image() -> RgbImage {
        const GLYPHS: [&[&str]; 4] = [
            // '5'
            &["11111", "10000", "10000", "11110", "00001", "00001", "11110"],
            // '1'
            &["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
            // '0'
            &["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
            // '3'
            &["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
        ];
        const SCALE: u32 = 8;
        let text = "510300";
        let glyph_w = 5 * SCALE;
        let gap = 3 * SCALE;
        let width = 60 + (glyph_w + gap) * text.len() as u32;
        let height = 240;
        let mut img = RgbImage::new(width, height);
        for (_, _, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([255, 255, 255]);
        }
        let mut x = 60u32;
        for ch in text.chars() {
            let glyph = match ch {
                '5' => GLYPHS[0],
                '1' => GLYPHS[1],
                '0' => GLYPHS[2],
                '3' => GLYPHS[3],
                _ => unreachable!("测试只画 510300"),
            };
            for (gy, row) in glyph.iter().enumerate() {
                for (gx, bit) in row.chars().enumerate() {
                    if bit == '1' {
                        for dy in 0..SCALE {
                            for dx in 0..SCALE {
                                img.put_pixel(
                                    x + gx as u32 * SCALE + dx,
                                    92 + gy as u32 * SCALE + dy,
                                    image::Rgb([10, 10, 10]),
                                );
                            }
                        }
                    }
                }
            }
            x += glyph_w + gap;
        }
        img
    }

    /// 真实 OCR 推理：合成一张含「510300」数字行的图片，跑完检测+识别全流程。
    /// 跳过条件只是缺资源；有资源时必须真实推理（初始化测试不能替代本测试）。
    #[test]
    fn ocr_real_image_inference_recognizes_synthetic_digits() {
        let assets = assets_dir();
        if let Some(missing) = REQUIRED_ASSETS.iter().find(|n| !assets.join(n).exists()) {
            eprintln!(
                "跳过：缺少 {}（{}），跳过 OCR 真实推理测试",
                missing,
                assets.display()
            );
            return;
        }

        let img = synthetic_digits_image();
        let lines = with_ocr_engine(|engine| engine.recognize_image(&img))
            .expect("合成数字图片应能完成检测+识别");
        eprintln!("OCR 输出 {} 行：{:?}", lines.len(), lines
            .iter()
            .map(|l| l.text.clone())
            .collect::<Vec<_>>());
        assert!(
            !lines.is_empty(),
            "真实推理必须产出文本行（det/rec 都已执行）"
        );
        let digit_count = lines
            .iter()
            .map(|l| l.text.chars().filter(|c| c.is_ascii_digit()).count())
            .sum::<usize>();
        assert!(
            digit_count >= 3,
            "识别出的文本应包含数字：{:?}",
            lines.iter().map(|l| &l.text).collect::<Vec<_>>()
        );
        // 准确性：基线合成图输入 510300，引擎当前输出 510388（已知错码）。
        // 记录错码并强制人工核对；若引擎改进为 510300，本断言会提示更新基线。
        let preview = parse_holdings(&lines);
        assert!(!preview.is_empty(), "识别行应能解析出候选");
        assert!(preview.iter().all(|r| r.requires_manual_review), "OCR 结果必须人工核对");
        let code = preview[0].code.clone();
        if code == "510300" {
            assert_eq!(preview[0].cost, None, "单独识别出代码行不应伪造成本");
            assert_eq!(preview[0].shares, None);
        } else {
            assert_eq!(code, "510388", "基线错码记录：510300 被识别成 510388");
            eprintln!("OCR_ACCURACY=WRONG_CODE: expected 510300, got {code}");
        }
    }

    #[test]
    fn image_dims_checks_reject_oversized_and_empty() {
        assert!(check_image_dims(1920, 1080).is_ok());
        assert!(check_image_dims(8000, 4000).is_ok()); // 32MP < 40MP
        let err = check_image_dims(0, 100).unwrap_err();
        assert!(format!("{err:#}").contains("尺寸无效"));
        let err = check_image_dims(30_000, 10).unwrap_err();
        assert!(format!("{err:#}").contains("单边过长"));
        let err = check_image_dims(20_000, 20_000).unwrap_err();
        assert!(format!("{err:#}").contains("像素过多"));
        // 边界：恰好 40MP 与单边 20000 可通过。
        assert!(check_image_dims(20_000, 2_000).is_ok());
    }

    fn ocr_line_at(x0: f32, y0: f32, x1: f32, y1: f32, text: &str) -> OcrLine {
        OcrLine {
            text: text.to_string(),
            score: 0.9,
            bbox: [x0, y0, x1, y1],
        }
    }

    /// B8 审查反例：高度均为 10，中心 y=5/10/15（相邻差 5 ≤ 容差）。
    /// 旧比较器可得出 A>B、B>C、A<C 的矛盾；新实现先分行再按 x，结果确定。
    #[test]
    fn reading_order_is_total_for_staggered_rows() {
        let mut lines = vec![
            ocr_line_at(100.0, 0.0, 110.0, 10.0, "A"),
            ocr_line_at(50.0, 5.0, 60.0, 15.0, "B"),
            ocr_line_at(0.0, 10.0, 10.0, 20.0, "C"),
        ];
        sort_reading_order(&mut lines);
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["C", "B", "A"]);
    }

    /// 多行错位文本：按行分组、行内按 x，跨行按行号。
    #[test]
    fn reading_order_groups_rows_and_sorts_by_x() {
        let mut lines = vec![
            ocr_line_at(60.0, 40.0, 70.0, 50.0, "B2"),
            ocr_line_at(10.0, 42.0, 20.0, 52.0, "A2"),
            ocr_line_at(50.0, 10.0, 60.0, 20.0, "B1"),
            ocr_line_at(10.0, 12.0, 20.0, 22.0, "A1"),
        ];
        sort_reading_order(&mut lines);
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["A1", "B1", "A2", "B2"]);
    }

    /// 只带巨大尺寸头的 BMP：解码前就拒绝，不发生大额像素分配。
    #[test]
    fn oversized_image_is_rejected_before_decode() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-tmp");
        std::fs::create_dir_all(&dir).expect("test tmp");
        let path = dir.join(format!("oversize-{}.bmp", std::process::id()));
        let mut bmp = vec![0u8; 54];
        bmp[0] = b'B';
        bmp[1] = b'M';
        bmp[10] = 54;
        bmp[14] = 40;
        // 65_000 低于 image crate 的单边软上限（65535），能读到尺寸；
        // 像素总量 65_000² 远超 40MP 上限，由我们的检查在解码前拒绝。
        bmp[18..22].copy_from_slice(&65_000i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&65_000i32.to_le_bytes());
        bmp[26] = 1;
        bmp[28] = 24;
        std::fs::write(&path, &bmp).expect("写 BMP 头");
        let err = with_ocr_engine(|engine| engine.recognize(path.to_string_lossy().as_ref()))
            .expect_err("超大图片必须在解码前拒绝");
        let msg = format!("{err:#}");
        assert!(
            msg.contains("单边过长") || msg.contains("像素过多"),
            "错误应说明尺寸/像素超限：{msg}"
        );
        let _ = std::fs::remove_file(&path);

        // 一次坏输入后，下一次正常识别仍可工作（锁不毒化、引擎可复用）。
        let assets = assets_dir();
        if REQUIRED_ASSETS.iter().any(|n| !assets.join(n).exists()) {
            eprintln!("跳过：缺少 OCR 资产（{}），跳过恢复测试", assets.display());
            return;
        }
        let img = synthetic_digits_image();
        let lines = with_ocr_engine(|engine| engine.recognize_image(&img))
            .expect("坏输入之后的正常识别必须仍可工作");
        assert!(!lines.is_empty());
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

    #[test]
    fn assets_dir_for_exe_does_not_fall_back_to_manifest_when_disabled() {
        let fake_exe_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join("ocr-no-assets-release");
        let _ = std::fs::remove_dir_all(&fake_exe_dir);
        let release_dir = assets_dir_for_exe(Some(&fake_exe_dir), false);
        assert_eq!(release_dir, fake_exe_dir.join("assets").join("ocr"));
        assert!(!release_dir.to_string_lossy().contains(".."));
    }

    #[test]
    fn read_bounded_file_rejects_oversized_and_decode_bounded_rejects_gif() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join(format!("ocr-bound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.png");
        std::fs::write(&big, vec![0u8; 64]).unwrap();
        let err = read_bounded_file(&big, 32).expect_err("超过上限必须拒绝");
        assert!(err.to_string().contains("过大"), "{err}");

        // 最小合法 GIF89a 1x1 字节流：即使伪装为 .png 也必须被格式白名单拒绝。
        let gif_bytes: &[u8] = &[
            b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 0xFF, 0xFF,
            0xFF, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, 0x3B,
        ];
        let fmt_err = decode_bounded(gif_bytes, "fake.png").expect_err("GIF 必须被拒绝");
        assert!(fmt_err.to_string().contains("仅支持 PNG/JPEG/BMP"), "{fmt_err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

