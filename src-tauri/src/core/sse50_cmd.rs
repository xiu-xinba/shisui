//! 上证50 最小研究卡：仅桌面 Tauri 可用的手工 CSV 预览/导入入口。
//! serve/demo 在 commands::dispatch 中显式 unsupported；只有 Tauri 直接注册可写本机 DB。
use crate::core::db::ShisuiDb;
use crate::core::sse50::{self as S, Sse50ImportCommit, Sse50ImportPreview};

#[tauri::command]
pub fn preview_sse50_financials_csv(text: String) -> Result<Sse50ImportPreview, String> {
    let dir = crate::core::store::data_dir();
    let db = ShisuiDb::open_at(&dir)?;
    S::preview_sse50_financials_csv(&db, &text)
}

#[tauri::command]
pub fn import_sse50_financials_csv(text: String) -> Result<Sse50ImportCommit, String> {
    let dir = crate::core::store::data_dir();
    let mut db = ShisuiDb::open_at(&dir)?;
    S::import_sse50_financials_csv(&mut db, &text)
}
