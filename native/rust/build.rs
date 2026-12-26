//! OHOS 适配层 build.rs：提供上游 build_flavor / i18n.rs 所需的编译期产物。
//!
//! - `STENCILCRAFT_BUILT_VERSION`：与上游稳定版一致（CARGO_PKG_VERSION = 0.1.0）。
//! - `$OUT_DIR/craft_i18n.rs`：上游 i18n.rs `include!` 的翻译目录表。
//!   上游默认无 CRAFT_I18N_DIR 时也是 `&[]`（英文）；如提供外部 catalogs 目录
//!   可通过 CRAFT_I18N_DIR 注入（含 <lang>/common.tsv 与 <lang>/stencilcraft.tsv）。

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=CRAFT_I18N_DIR");
    println!("cargo:rustc-check-cfg=cfg(stencilcraft_nightly_v1)");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
    println!("cargo:rustc-env=STENCILCRAFT_BUILT_VERSION={version}");

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default());
    let out_file = out_dir.join("craft_i18n.rs");
    let dir = match std::env::var("CRAFT_I18N_DIR") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v),
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("i18n"),
    };
    let mut code = String::from("pub static CRAFT_I18N: &craft_i18n::Embedded = &[\n");
    {
        let locales = if dir.join("locales").is_dir() {
            dir.join("locales")
        } else {
            dir
        };
        if let Ok(entries) = std::fs::read_dir(&locales) {
            println!("cargo:rerun-if-changed={}", locales.display());
            let mut list: Vec<(String, Option<PathBuf>, Option<PathBuf>)> = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let Some(code) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let common = path.join("common.tsv");
                let app = path.join("stencilcraft.tsv");
                let common = common.is_file().then_some(common);
                let app = app.is_file().then_some(app);
                if common.is_none() && app.is_none() {
                    continue;
                }
                if let Some(ref p) = common {
                    println!("cargo:rerun-if-changed={}", p.display());
                }
                if let Some(ref p) = app {
                    println!("cargo:rerun-if-changed={}", p.display());
                }
                list.push((code.to_string(), common, app));
            }
            list.sort_by(|a, b| a.0.cmp(&b.0));
            for (lang, common, app) in list {
                let c = common
                    .map(|p| format!("include_str!({:?})", p.to_string_lossy().as_ref()))
                    .unwrap_or_else(|| "\"\"".into());
                let a = app
                    .map(|p| format!("include_str!({:?})", p.to_string_lossy().as_ref()))
                    .unwrap_or_else(|| "\"\"".into());
                let _ = writeln!(code, "    ({:?}, {c}, {a}),", lang);
            }
        }
    }
    code.push_str("];\n");
    if std::fs::read_to_string(&out_file).ok().as_deref() != Some(code.as_str()) {
        let _ = std::fs::write(&out_file, code);
    }
}
