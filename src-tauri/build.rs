fn main() {
    // 前端资产生成期嵌入，任何前端变更都要触发重编
    println!("cargo:rerun-if-changed=../src");
    // 第四段修订号（1.3.10.1 这类同 patch 内的小步更新）：
    // Cargo.toml 必须保持三段 semver，第四段单独放在 installer/version.4th；
    // 编译期嵌入，运行期 current_version() 用它拼出真实四段版本，
    // 否则 .1 安装后应用仍报 1.3.10，会永远提示「有更新」。
    let fourth_raw = std::fs::read_to_string("../installer/version.4th")
        .expect("failed to read ../installer/version.4th");
    let fourth = fourth_raw.trim_start_matches('\u{feff}').trim();
    let valid_fourth = !fourth.is_empty()
        && fourth.bytes().all(|b| b.is_ascii_digit())
        && (fourth == "0" || !fourth.starts_with('0'))
        && fourth.parse::<u16>().is_ok();
    if !valid_fourth {
        panic!("invalid ../installer/version.4th: {fourth:?} (expected 0 or 1..=65535 without leading zeros)");
    }
    println!("cargo:rustc-env=SHISUI_VERSION_4TH={fourth}");
    println!("cargo:rerun-if-changed=../installer/version.4th");
    tauri_build::build()
}
