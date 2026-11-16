fn main() {
    // 前端资产生成期嵌入，任何前端变更都要触发重编
    println!("cargo:rerun-if-changed=../src");
    tauri_build::build()
}
