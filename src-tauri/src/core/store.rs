//! 本地持仓存取（%APPDATA%\ashare-quant\holdings.json）与代码→新浪符号映射。
//!
//! 写入采用“同目录临时文件 + sync_all + rename”的原子替换，并在覆盖前备份为
//! `holdings.json.bak`；读取遇到损坏 JSON 时显式报错，不再静默当成空持仓。
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// 进程内串行化 holdings.json 的读写；跨进程由 rename 的原子性保证读者不会看到半个文件。
static STORE_LOCK: Mutex<()> = Mutex::new(());

/// --serve --data-dir 的进程级覆盖；必须在任何 store 调用前设置。
static DATA_DIR_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// 无 holdings.json 时的 revision 哨兵；不用 mtime，避免时间精度/时区影响。
pub const ABSENT_REVISION: &str = "sha256:absent";

/// 网页端 checked save 的稳定冲突前缀。
pub const HOLDINGS_CONFLICT: &str =
    "HOLDINGS_CONFLICT: 持仓已在另一个窗口更新，请重新读取后再提交";

const REVISION_PREFIX: &str = "sha256:";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Holding {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub cost: f64,
    #[serde(default)]
    pub shares: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<String>,
}

/// load_holdings_state 的返回：持仓内容 + 与文件原始字节一致的 revision。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HoldingsState {
    pub holdings: Vec<Holding>,
    pub revision: String,
}

/// save_holdings_checked 的返回：写入成功后的新 revision。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HoldingsRevision {
    pub revision: String,
}

/// --serve：设置进程级数据目录（只允许一次）。返回是否首次设置成功。
pub fn set_data_dir_override(path: PathBuf) -> bool {
    DATA_DIR_OVERRIDE.set(path).is_ok()
}

/// 是否处于 `--data-dir` 隔离覆盖模式。
pub fn data_dir_overridden() -> bool {
    DATA_DIR_OVERRIDE.get().is_some()
}

/// 真实桌面应用数据目录（%APPDATA%\ashare-quant）；不创建目录。
/// serve 用它做“禁止与桌面共用”的拒绝基准。
pub fn default_app_data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("ashare-quant")
}

fn is_verbatim_disk_str(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 7
        && bytes.starts_with(br"\\?\")
        && bytes[4].is_ascii_alphabetic()
        && bytes[5] == b':'
        && (bytes[6] == b'\\' || bytes[6] == b'/')
}

/// 拒绝空路径、NUL 字节、UNC 网络共享与非磁盘设备前缀路径（先于任何 filesystem 访问执行）。
pub fn is_disallowed_local_path(path: &Path, raw_hint: Option<&str>) -> bool {
    use std::path::{Component, Prefix};
    let hint = raw_hint.or_else(|| path.to_str());
    if let Some(raw) = hint {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.contains('\0') || trimmed.starts_with("//") {
            return true;
        }
        if trimmed.starts_with(r"\\") && !is_verbatim_disk_str(trimmed) {
            return true;
        }
    }
    for comp in path.components() {
        if let Component::Prefix(prefix) = comp {
            return !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_));
        }
    }
    false
}

fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if is_verbatim_disk_str(&text) {
        PathBuf::from(&text[4..])
    } else {
        path
    }
}

/// 规范化路径用于目录相等/包含比较（不创建目标目录）：
/// 展开相对路径、消去 `.`/`..`、对最深已存在祖先 canonicalize 后拼回尾段，
/// 并剥离 Windows `\\?\` 前缀且在 Windows 上统一小写。
pub fn normalize_path_for_compare(path: &Path) -> PathBuf {
    use std::path::Component;
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut lexical = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                lexical.pop();
            }
            other => lexical.push(other.as_os_str()),
        }
    }
    let mut cursor = lexical.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let resolved = loop {
        if cursor.exists() {
            if let Ok(canon) = std::fs::canonicalize(cursor) {
                let mut base = strip_verbatim_prefix(canon);
                for seg in tail.into_iter().rev() {
                    base.push(seg);
                }
                break base;
            }
        }
        match (cursor.parent(), cursor.file_name()) {
            (Some(parent), Some(name)) if parent != cursor => {
                tail.push(name.to_os_string());
                cursor = parent;
            }
            _ => break strip_verbatim_prefix(lexical),
        }
    };
    #[cfg(windows)]
    {
        let normalized = resolved.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
        let trimmed = normalized.trim_end_matches('\\');
        if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
            PathBuf::from(format!("{trimmed}\\"))
        } else {
            PathBuf::from(trimmed)
        }
    }
    #[cfg(not(windows))]
    {
        resolved
    }
}

/// 判断 `candidate` 是否与 `base` 为同一目录或位于其子目录下。
pub fn is_same_or_inside_dir(candidate: &Path, base: &Path) -> bool {
    let cand = normalize_path_for_compare(candidate);
    let root = normalize_path_for_compare(base);
    cand == root || cand.starts_with(&root)
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = DATA_DIR_OVERRIDE.get() {
        let _ = std::fs::create_dir_all(dir);
        return dir.clone();
    }
    let dir = default_app_data_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn holdings_path() -> PathBuf {
    data_dir().join("holdings.json")
}

fn with_store_lock<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    let _guard = STORE_LOCK
        .lock()
        .map_err(|_| anyhow!("持仓存储锁已损坏，请重启软件"))?;
    f()
}

pub fn load_holdings() -> Result<Vec<Holding>> {
    with_store_lock(|| load_holdings_from(&holdings_path()))
}

pub fn save_holdings(holdings: &[Holding]) -> Result<()> {
    with_store_lock(|| save_holdings_to(&holdings_path(), holdings))
}

/// 读取持仓 + 当前 revision；首次使用（文件不存在）返回空数组和 `sha256:absent`。
pub fn load_holdings_state() -> Result<HoldingsState> {
    with_store_lock(|| load_holdings_state_from(&holdings_path()))
}

/// 带基线 revision 的保存：在 STORE_LOCK 内重新读取当前 revision 并比较。
pub fn save_holdings_checked(
    holdings: &[Holding],
    expected_revision: &str,
) -> Result<HoldingsRevision> {
    with_store_lock(|| {
        save_holdings_checked_to(&holdings_path(), holdings, expected_revision)
    })
}

/// 读取指定文件：不存在视为首次使用（空列表）；存在但读取/解析失败时返回错误，
/// 错误中带上路径与 `.bak` 恢复提示。不会自动改读 `.bak`，避免掩盖损坏。
fn load_holdings_from(path: &Path) -> Result<Vec<Holding>> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<Vec<Holding>>(&text).with_context(|| {
            format!(
                "{} 损坏，无法解析；可从 {}.bak 恢复",
                path.display(),
                path.display()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e).with_context(|| {
            format!(
                "读取 {} 失败；若文件损坏，可从 {}.bak 恢复",
                path.display(),
                path.display()
            )
        }),
    }
}

fn revision_for_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("{REVISION_PREFIX}{hex}")
}

/// 读取指定文件的持仓与原始字节 revision；不存在返回 absent 哨兵。
fn load_holdings_state_from(path: &Path) -> Result<HoldingsState> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let holdings = serde_json::from_slice::<Vec<Holding>>(&bytes).with_context(|| {
                format!(
                    "{} 损坏，无法解析；可从 {}.bak 恢复",
                    path.display(),
                    path.display()
                )
            })?;
            Ok(HoldingsState {
                holdings,
                revision: revision_for_bytes(&bytes),
            })
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HoldingsState {
            holdings: Vec::new(),
            revision: ABSENT_REVISION.to_string(),
        }),
        Err(e) => Err(e).with_context(|| {
            format!(
                "读取 {} 失败；若文件损坏，可从 {}.bak 恢复",
                path.display(),
                path.display()
            )
        }),
    }
}

/// 只读取当前文件字节的 revision；不解析内容，损坏文件也能得到其基线哈希。
fn current_revision_from(path: &Path) -> Result<String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(revision_for_bytes(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok(ABSENT_REVISION.to_string())
        }
        Err(e) => Err(e).with_context(|| {
            format!(
                "读取 {} 失败；若文件损坏，可从 {}.bak 恢复",
                path.display(),
                path.display()
            )
        }),
    }
}

fn normalize_expected_revision(value: &str) -> Result<String> {
    let value = value.trim();
    if value == ABSENT_REVISION {
        return Ok(ABSENT_REVISION.to_string());
    }
    let Some(hex) = value.strip_prefix(REVISION_PREFIX) else {
        return Err(anyhow!(
            "expected_revision 无效：必须为 sha256:<64位十六进制> 或 sha256:absent"
        ));
    };
    if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(anyhow!(
            "expected_revision 无效：必须为 sha256:<64位十六进制> 或 sha256:absent"
        ));
    }
    Ok(format!("{REVISION_PREFIX}{}", hex.to_ascii_lowercase()))
}

/// 校验持仓记录数值合法性：份额必须为非负有限值，成本必须为有限值（允许负摊薄成本）。
pub fn validate_holdings(holdings: &[Holding]) -> Result<()> {
    for (idx, h) in holdings.iter().enumerate() {
        if !h.shares.is_finite() || h.shares < 0.0 {
            return Err(anyhow!(
                "持仓第 {} 项（{}）份额无效：必须为非负有限数值",
                idx + 1,
                h.code.trim()
            ));
        }
        if !h.cost.is_finite() {
            return Err(anyhow!(
                "持仓第 {} 项（{}）成本无效：必须为有限数值",
                idx + 1,
                h.code.trim()
            ));
        }
    }
    Ok(())
}

/// checked save 的核心；调用方必须已持有 STORE_LOCK。
fn save_holdings_checked_to(
    path: &Path,
    holdings: &[Holding],
    expected_revision: &str,
) -> Result<HoldingsRevision> {
    validate_holdings(holdings)?;
    let expected = normalize_expected_revision(expected_revision)?;
    let current = current_revision_from(path)?;
    if current != expected {
        return Err(anyhow!(HOLDINGS_CONFLICT));
    }
    let revision = save_holdings_to_revision(path, holdings)?;
    Ok(HoldingsRevision { revision })
}

/// 原子写入指定文件：备份旧文件 → 写同目录唯一临时文件并 sync_all → rename 覆盖。
/// 任一步失败都会清理临时文件，目标文件保持原样。
fn save_holdings_to(path: &Path, holdings: &[Holding]) -> Result<()> {
    validate_holdings(holdings)?;
    save_holdings_to_revision(path, holdings).map(|_| ())
}

/// 与 [`save_holdings_to`] 相同的原子写，成功后返回实际写入字节的 revision。
fn save_holdings_to_revision(path: &Path, holdings: &[Holding]) -> Result<String> {
    validate_holdings(holdings)?;
    let data = serde_json::to_vec_pretty(holdings)?;
    let revision = revision_for_bytes(&data);
    let dir = path
        .parent()
        .ok_or_else(|| anyhow!("持仓路径无效：{}", path.display()))?;
    std::fs::create_dir_all(dir)
        .with_context(|| format!("创建持仓目录 {} 失败", dir.display()))?;

    // 0. 目标已存在则必须先能解析：损坏时拒绝覆盖，不备份、不写临时文件、不碰目标。
    //    （文件不存在时 load_holdings_from 返回 Ok(空)，即首次使用允许保存。）
    if let Err(e) = load_holdings_from(path) {
        return Err(e).context("现有 holdings.json 损坏，拒绝覆盖；请修复或恢复 .bak 后再保存");
    }

    // 1. 备份旧文件；备份失败直接中止，不覆盖目标。
    match std::fs::metadata(path) {
        Ok(_) => {
            let bak = backup_path(path);
            std::fs::copy(path, &bak)
                .with_context(|| format!("备份 {} 到 {} 失败", path.display(), bak.display()))?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(e).with_context(|| format!("检查持仓文件 {} 失败", path.display()));
        }
    }

    // 2. 写同目录唯一临时文件（PID + 纳秒 + 序号），create_new 防止撞名。
    let (tmp, mut file) = create_temp_file(path)
        .with_context(|| format!("创建持仓临时文件失败（{}）", path.display()))?;
    let written = file.write_all(&data).and_then(|_| file.sync_all());
    drop(file); // Windows 下需先关闭句柄，rename 才能替换目标。
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("写入临时文件 {} 失败", tmp.display()));
    }

    // 3. 原子替换目标；失败时删除临时文件，旧文件保持不变。
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| {
            format!(
                "替换 {} 失败（原文件未改动）：临时文件 {}",
                path.display(),
                tmp.display()
            )
        });
    }
    Ok(revision)
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}

fn create_temp_file(path: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("holdings.json");
    let pid = std::process::id();
    for attempt in 0..16u32 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = dir.join(format!(".{base}.tmp.{pid}.{nanos}.{attempt}"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "无法创建唯一的临时文件",
    ))
}

/// 指数代码 → 新浪行情符号：000xxx（上证/中证指数系）为沪市，399xxx（深证指数系）为深市。
/// 与证券代码的「首位数字」规则不同——指数以代码段划分（如 000300 是沪市沪深300 指数）。
pub fn index_symbol(code: &str) -> Option<String> {
    let code = code.trim();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if code.starts_with("000") {
        return Some(format!("sh{code}"));
    }
    if code.starts_with("399") {
        return Some(format!("sz{code}"));
    }
    None
}

/// ETF/股票代码 → 新浪行情符号：5/6 开头为沪市，1/0/3 开头为深市。
pub fn sina_symbol(code: &str) -> Option<String> {
    let code = code.trim();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let prefix = match code.chars().next()? {
        '5' | '6' => "sh",
        '1' | '0' | '3' => "sz",
        _ => return None,
    };
    Some(format!("{prefix}{code}"))
}

/// 通用原子写：同目录唯一临时文件（create_new）+ sync_all + rename 覆盖。
/// 任一步失败都会清理临时文件，目标文件保持原样（不被半截数据破坏）。
/// 供 ai_config / app_prefs / window_state / 报告 / 更新状态等小文件复用。
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow!("路径无效：{}", path.display()))?;
    std::fs::create_dir_all(dir)
        .with_context(|| format!("创建目录 {} 失败", dir.display()))?;
    let (tmp, mut file) = create_temp_file(path)
        .with_context(|| format!("创建临时文件失败（{}）", path.display()))?;
    let written = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("写入临时文件 {} 失败", tmp.display()));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| {
            format!(
                "替换 {} 失败（原文件未改动）：临时文件 {}",
                path.display(),
                tmp.display()
            )
        });
    }
    Ok(())
}

/// `--serve` 数据目录的跨进程单实例锁。
///
/// 用独占锁文件（Windows `share_mode(0)`）：句柄归属对象而非线程，天然 `Send` 安全、
/// 不可重入，进程退出或崩溃时由 OS 自动释放。
#[derive(Debug)]
pub struct ServeDataDirLock {
    #[cfg(windows)]
    _file: std::fs::File,
}

/// 锁名取数据目录 canonical 路径的 SHA-256 前 16 字节（用于诊断与兼容标识）。
pub fn serve_lock_name(canonical_dir: &Path) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical_dir.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("Global\\ShisuiServe-{hex}")
}

/// 占用数据目录锁；已被另一个 `--serve` 实例（或同线程）占用时返回 `SERVE_DATA_DIR_IN_USE`。
pub fn acquire_serve_data_dir_lock(dir: &Path) -> Result<ServeDataDirLock, String> {
    let canonical = std::fs::canonicalize(dir)
        .map_err(|e| format!("canonicalize 数据目录失败：{e}"))?;
    let name = serve_lock_name(&canonical);
    acquire_lock_file(&canonical, &name)
}

#[cfg(windows)]
fn acquire_lock_file(canonical_dir: &Path, name: &str) -> Result<ServeDataDirLock, String> {
    use std::os::windows::fs::OpenOptionsExt;
    let lock_path = canonical_dir.join(".serve.lock");
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(&lock_path)
    {
        Ok(file) => Ok(ServeDataDirLock { _file: file }),
        Err(e) if matches!(e.raw_os_error(), Some(32) | Some(33)) => Err(format!(
            "SERVE_DATA_DIR_IN_USE：数据目录已被另一个 --serve 实例占用（{name}）"
        )),
        Err(e) => Err(format!("获取数据目录锁失败：{e}")),
    }
}

#[cfg(not(windows))]
fn acquire_lock_file(_canonical_dir: &Path, _name: &str) -> Result<ServeDataDirLock, String> {
    Ok(ServeDataDirLock {})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// 独立的临时目录：放在 target/test-tmp 下，避免碰真实 APPDATA，也不依赖系统临时目录权限。
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join("test-tmp")
                .join(format!(
                    "store-{tag}-{}-{nanos}-{}",
                    std::process::id(),
                    SEQ.fetch_add(1, Ordering::Relaxed)
                ));
            std::fs::create_dir_all(&path).expect("创建测试临时目录失败");
            Self { path }
        }

        fn holdings(&self) -> PathBuf {
            self.path.join("holdings.json")
        }

        fn bak(&self) -> PathBuf {
            self.path.join("holdings.json.bak")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn sample(code: &str, name: &str, cost: f64, shares: f64) -> Holding {
        Holding {
            code: code.into(),
            name: name.into(),
            cost,
            shares,
            ..Default::default()
        }
    }

    #[test]
    fn index_symbol_mapping() {
        assert_eq!(index_symbol("000300").as_deref(), Some("sh000300"));
        assert_eq!(index_symbol("000905").as_deref(), Some("sh000905"));
        assert_eq!(index_symbol("000688").as_deref(), Some("sh000688"));
        assert_eq!(index_symbol("399006").as_deref(), Some("sz399006"));
        assert_eq!(index_symbol("399975").as_deref(), Some("sz399975"));
        assert!(index_symbol("510300").is_none(), "证券代码不是指数代码");
        assert!(index_symbol("abc").is_none());
        assert!(index_symbol("").is_none());
    }

    #[test]
    fn symbol_mapping() {
        assert_eq!(sina_symbol("510300").as_deref(), Some("sh510300"));
        assert_eq!(sina_symbol("159915").as_deref(), Some("sz159915"));
        assert_eq!(sina_symbol("512880").as_deref(), Some("sh512880"));
        assert!(sina_symbol("abc").is_none());
        assert!(sina_symbol("51030").is_none());
        assert!(sina_symbol("").is_none());
    }

    #[test]
    fn holdings_roundtrip_serde() {
        let items = vec![Holding {
            code: "510300".into(),
            name: "沪深300ETF".into(),
            cost: 3.9,
            shares: 1000.0,
            ..Default::default()
        }];
        let text = serde_json::to_string(&items).unwrap();
        let back: Vec<Holding> = serde_json::from_str(&text).unwrap();
        assert_eq!(back[0].code, "510300");
        assert!((back[0].shares - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn missing_file_loads_as_empty() {
        let dir = TempDir::new("missing");
        let got = load_holdings_from(&dir.holdings()).expect("文件不存在应视为空持仓");
        assert!(got.is_empty());
    }

    #[test]
    fn save_then_load_roundtrip() {
        let dir = TempDir::new("roundtrip");
        let path = dir.holdings();
        let items = vec![sample("510300", "沪深300ETF", 3.9, 1000.0)];
        save_holdings_to(&path, &items).unwrap();

        let back = load_holdings_from(&path).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].code, "510300");
        assert_eq!(back[0].name, "沪深300ETF");
        assert!((back[0].cost - 3.9).abs() < 1e-9);
        assert!((back[0].shares - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn corrupt_json_reports_error_and_keeps_file() {
        let dir = TempDir::new("corrupt");
        let path = dir.holdings();
        std::fs::write(&path, "{bad").unwrap();

        let err = load_holdings_from(&path).expect_err("损坏的 JSON 必须报错");
        let msg = format!("{err:#}");
        assert!(msg.contains("holdings.json"), "错误应包含路径：{msg}");
        assert!(
            msg.contains("holdings.json.bak"),
            "错误应提示 .bak 恢复：{msg}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"{bad");
    }

    #[test]
    fn non_array_json_reports_error() {
        let dir = TempDir::new("nonarray");
        let path = dir.holdings();
        std::fs::write(&path, r#"{"code":"510300"}"#).unwrap();
        assert!(load_holdings_from(&path).is_err());
    }

    #[test]
    fn save_backs_up_previous_file() {
        let dir = TempDir::new("backup");
        let path = dir.holdings();
        let old = vec![sample("510300", "旧持仓", 1.0, 100.0)];
        let new = vec![sample("159915", "新持仓", 2.0, 200.0)];

        save_holdings_to(&path, &old).unwrap();
        save_holdings_to(&path, &new).unwrap();

        let bak = load_holdings_from(&dir.bak()).expect("备份文件应可解析");
        assert_eq!(bak.len(), 1);
        assert_eq!(bak[0].code, "510300");
        let now = load_holdings_from(&path).unwrap();
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].code, "159915");
    }

    #[test]
    fn save_refuses_to_overwrite_corrupt_target() {
        let dir = TempDir::new("refuse-corrupt");
        let path = dir.holdings();
        std::fs::write(&path, "{bad").unwrap();
        std::fs::write(
            dir.bak(),
            r#"[{"code":"510300","name":"备份持仓","cost":3.9,"shares":1000.0}]"#,
        )
        .unwrap();

        let target_before = std::fs::read(&path).unwrap();
        let bak_before = std::fs::read(dir.bak()).unwrap();
        let new = [sample("159915", "新持仓", 2.0, 200.0)];

        let err = save_holdings_to(&path, &new).expect_err("损坏的目标文件必须拒绝覆盖");
        let msg = format!("{err:#}");
        assert!(msg.contains("拒绝覆盖"), "错误应说明拒绝覆盖：{msg}");

        assert_eq!(std::fs::read(&path).unwrap(), target_before);
        assert_eq!(std::fs::read(dir.bak()).unwrap(), bak_before);
        let left: Vec<String> = std::fs::read_dir(&dir.path)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            left.iter().all(|n| !n.contains(".tmp")),
            "拒绝覆盖时不应留下临时文件：{left:?}"
        );
    }

    #[test]
    fn save_is_atomic_and_leaves_no_tmp() {
        let dir = TempDir::new("atomic");
        let path = dir.holdings();
        save_holdings_to(&path, &[sample("510300", "沪深300ETF", 3.9, 1000.0)]).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        let parsed: Vec<Holding> = serde_json::from_str(&text).expect("目标文件应是完整 JSON");
        assert_eq!(parsed.len(), 1);

        let left: Vec<String> = std::fs::read_dir(&dir.path)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            left.iter().all(|n| !n.contains(".tmp")),
            "目录中不应遗留临时文件：{left:?}"
        );
    }

    #[test]
    fn empty_holdings_roundtrip() {
        let dir = TempDir::new("empty");
        let path = dir.holdings();
        save_holdings_to(&path, &[]).unwrap();
        assert!(load_holdings_from(&path).unwrap().is_empty());
    }

    #[test]
    fn state_uses_absent_sentinel_and_revision_tracks_written_bytes() {
        let dir = TempDir::new("revision");
        let path = dir.holdings();
        let initial = load_holdings_state_from(&path).unwrap();
        assert_eq!(initial.revision, ABSENT_REVISION);
        assert!(initial.holdings.is_empty());

        let first_items = vec![sample("510300", "沪深300ETF", 3.9, 1000.0)];
        let first = save_holdings_checked_to(&path, &first_items, ABSENT_REVISION).unwrap();
        assert_eq!(
            first.revision,
            revision_for_bytes(&std::fs::read(&path).unwrap()),
            "返回 revision 必须与最终写入字节一致"
        );
        let state = load_holdings_state_from(&path).unwrap();
        assert_eq!(state.revision, first.revision);
        assert_eq!(state.holdings[0].code, "510300");

        let same = save_holdings_checked_to(&path, &first_items, &first.revision).unwrap();
        assert_eq!(same.revision, first.revision, "相同内容 revision 应稳定");

        let changed_items = vec![sample("159915", "创业板ETF", 2.0, 200.0)];
        let changed =
            save_holdings_checked_to(&path, &changed_items, &first.revision).unwrap();
        assert_ne!(changed.revision, first.revision);
        assert_eq!(
            load_holdings_state_from(&path).unwrap().revision,
            changed.revision
        );
    }

    #[test]
    fn checked_save_conflict_keeps_first_result_on_disk() {
        let dir = TempDir::new("conflict");
        let path = dir.holdings();
        save_holdings_to(&path, &[sample("510300", "初始", 1.0, 100.0)]).unwrap();
        let baseline = load_holdings_state_from(&path).unwrap().revision;

        let first = save_holdings_checked_to(
            &path,
            &[sample("510300", "第一个", 2.0, 200.0)],
            &baseline,
        )
        .unwrap();
        let err = save_holdings_checked_to(
            &path,
            &[sample("159915", "第二个", 3.0, 300.0)],
            &baseline,
        )
        .expect_err("旧 revision 必须冲突");
        let msg = format!("{err:#}");
        assert!(msg.starts_with(HOLDINGS_CONFLICT), "错误前缀不符：{msg}");

        let state = load_holdings_state_from(&path).unwrap();
        assert_eq!(state.revision, first.revision);
        assert_eq!(state.holdings[0].code, "510300", "磁盘保留第一个成功结果");
        assert_eq!(state.holdings[0].name, "第一个");
    }

    #[test]
    fn concurrent_checked_save_allows_exactly_one_writer() {
        use std::sync::{Arc, Barrier};

        let dir = TempDir::new("concurrent-checked");
        let path = dir.holdings();
        save_holdings_to(&path, &[sample("510300", "初始", 1.0, 100.0)]).unwrap();
        let baseline = load_holdings_state_from(&path).unwrap().revision;
        let barrier = Arc::new(Barrier::new(2));
        let submissions = [("510300", "线程一"), ("159915", "线程二")];

        let handles: Vec<_> = submissions
            .iter()
            .map(|(code, name)| {
                let path = path.clone();
                let expected = baseline.clone();
                let barrier = Arc::clone(&barrier);
                let item = vec![sample(code, name, 2.0, 200.0)];
                std::thread::spawn(move || {
                    barrier.wait();
                    with_store_lock(|| save_holdings_checked_to(&path, &item, &expected))
                })
            })
            .collect();
        let outcomes: Vec<_> = handles
            .into_iter()
            .map(|h| h.join().expect("线程不应 panic"))
            .collect();
        assert_eq!(
            outcomes.iter().filter(|r| r.is_ok()).count(),
            1,
            "同一 expected_revision 只能有一个成功：{outcomes:?}"
        );
        let loser = outcomes
            .iter()
            .find(|r| r.is_err())
            .expect("必须有一个冲突");
        let msg = format!("{:#}", loser.as_ref().unwrap_err());
        assert!(msg.starts_with(HOLDINGS_CONFLICT), "冲突前缀不符：{msg}");

        let winner_index = outcomes.iter().position(|r| r.is_ok()).unwrap();
        let disk = load_holdings_from(&path).unwrap();
        assert_eq!(disk[0].code, submissions[winner_index].0);
    }

    #[test]
    fn invalid_expected_revision_is_rejected_without_writing() {
        let dir = TempDir::new("bad-revision");
        let path = dir.holdings();
        let items = [sample("510300", "沪深300ETF", 3.9, 1000.0)];
        for bad in ["", "sha256:", "sha256:abc", "not-a-revision"] {
            let err = save_holdings_checked_to(&path, &items, bad)
                .expect_err("非法 expected_revision 必须报错");
            let msg = format!("{err:#}");
            assert!(
                msg.contains("expected_revision"),
                "错误应点名 expected_revision：{msg}"
            );
        }
        assert!(!path.exists(), "非法 revision 不得写盘");
    }

    #[test]
    fn checked_save_still_refuses_corrupt_target_when_revision_matches() {
        let dir = TempDir::new("checked-corrupt");
        let path = dir.holdings();
        std::fs::write(&path, b"{bad").unwrap();
        let corrupt_revision = revision_for_bytes(b"{bad");

        let err = save_holdings_checked_to(
            &path,
            &[sample("510300", "新持仓", 3.9, 1000.0)],
            &corrupt_revision,
        )
        .expect_err("损坏目标必须拒绝覆盖");
        let msg = format!("{err:#}");
        assert!(msg.contains("拒绝覆盖"), "错误应说明拒绝覆盖：{msg}");
        assert_eq!(std::fs::read(&path).unwrap(), b"{bad");
    }

    #[test]
    fn save_holdings_rejects_non_finite_and_negative_shares() {
        let dir = TempDir::new("reject-invalid-holdings");
        let path = dir.holdings();

        for bad in [
            sample("510300", "负份额", 3.9, -1.0),
            sample("510300", "NaN份额", 3.9, f64::NAN),
            sample("510300", "Inf份额", 3.9, f64::INFINITY),
            sample("510300", "NaN成本", f64::NAN, 100.0),
            sample("510300", "NegInf成本", f64::NEG_INFINITY, 100.0),
        ] {
            let items = [bad];
            assert!(
                validate_holdings(&items).is_err(),
                "validate_holdings 必须拒绝 {:?}",
                items[0]
            );
            assert!(
                save_holdings_to(&path, &items).is_err(),
                "save_holdings_to 必须拒绝 {:?}",
                items[0]
            );
            assert!(
                save_holdings_checked_to(&path, &items, ABSENT_REVISION).is_err(),
                "save_holdings_checked_to 必须拒绝 {:?}",
                items[0]
            );
            assert!(!path.exists(), "校验失败不得写入文件");
        }

        // 摊薄负成本且份额合法（含 0 份额）允许保存。
        let valid = [
            sample("510300", "摊薄负成本", -1.25, 1000.0),
            sample("159919", "清仓观察", 0.0, 0.0),
        ];
        let rev = save_holdings_checked_to(&path, &valid, ABSENT_REVISION)
            .expect("负成本与合法非负有限份额应允许保存");
        assert!(rev.revision.starts_with("sha256:"));
    }
}

#[cfg(all(test, windows))]
mod serve_lock_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn lock_dir(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join(format!(
                "serve-lock-{tag}-{}-{nanos}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&path).expect("创建测试临时目录失败");
        path
    }

    #[test]
    fn second_holder_on_the_same_dir_is_rejected() {
        let dir = lock_dir("same");
        let (held_tx, held_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let holder_dir = dir.clone();
        let holder = std::thread::spawn(move || {
            let lock = acquire_serve_data_dir_lock(&holder_dir).expect("首个持有者应加锁成功");
            held_tx.send(()).expect("通知主线程");
            release_rx.recv().expect("等待释放信号");
            drop(lock);
        });

        held_rx.recv().expect("等待持有者就绪");
        let second = acquire_serve_data_dir_lock(&dir);
        let msg = match second {
            Err(msg) => msg,
            Ok(_) => panic!("同一目录的第二个持有者必须被拒绝"),
        };
        assert!(msg.starts_with("SERVE_DATA_DIR_IN_USE"), "错误前缀不符：{msg}");

        release_tx.send(()).expect("通知持有者释放");
        holder.join().expect("持有者线程不应 panic");

        let again = acquire_serve_data_dir_lock(&dir);
        assert!(again.is_ok(), "释放后应可重新加锁：{:?}", again.err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn distinct_dirs_can_be_locked_at_the_same_time() {
        let a = lock_dir("a");
        let b = lock_dir("b");
        let first = acquire_serve_data_dir_lock(&a).expect("目录 A 应可加锁");
        let second = acquire_serve_data_dir_lock(&b).expect("目录 B 应可同时加锁");
        drop(first);
        drop(second);
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn lock_name_is_stable_for_the_same_dir_and_differs_across_dirs() {
        let a = lock_dir("name-a");
        let b = lock_dir("name-b");
        let name_a = serve_lock_name(&std::fs::canonicalize(&a).expect("canonicalize a"));
        let name_a_again = serve_lock_name(&std::fs::canonicalize(&a).expect("canonicalize a2"));
        let name_b = serve_lock_name(&std::fs::canonicalize(&b).expect("canonicalize b"));
        assert_eq!(name_a, name_a_again, "同一目录的锁名必须稳定");
        assert_ne!(name_a, name_b, "不同目录的锁名必须不同");
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[cfg(windows)]
    #[test]
    fn serve_lock_is_non_reentrant_and_releases_when_dropped_on_another_thread() {
        let dir = lock_dir("send-non-reentrant");
        let first = acquire_serve_data_dir_lock(&dir).expect("首次加锁应成功");
        let second = acquire_serve_data_dir_lock(&dir).expect_err("同线程重复加锁必须被拒绝");
        assert!(second.starts_with("SERVE_DATA_DIR_IN_USE"), "{second}");

        // 跨线程移动并 Drop 后，新线程必须能够重新加锁。
        let dropper = std::thread::spawn(move || {
            drop(first);
        });
        dropper.join().expect("释放线程不应 panic");

        let dir_c = dir.clone();
        let reacquired = std::thread::spawn(move || acquire_serve_data_dir_lock(&dir_c))
            .join()
            .expect("重新加锁线程不应 panic");
        assert!(reacquired.is_ok(), "跨线程释放后应可重新加锁：{:?}", reacquired.err());
        drop(reacquired);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
