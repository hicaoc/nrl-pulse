use std::fs;
use std::path::{Path, PathBuf};

fn collect_c_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("failed to read directory {}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.expect("failed to read directory entry");
        let path = entry.path();
        if path.is_dir() {
            collect_c_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("c") {
            out.push(path);
        }
    }
}

fn compile_dmr_vocoder() {
    let dmr_root = Path::new("native/dmr");
    let xombe_src = dmr_root.join("xombe/src");
    let mut files = vec![dmr_root.join("cdmr.c")];
    collect_c_files(&xombe_src, &mut files);
    files.sort();

    let mut build = cc::Build::new();
    build
        .files(&files)
        .include(dmr_root.join("include"))
        .include(dmr_root.join("xombe/include"))
        .include(&xombe_src)
        .warnings(false);

    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        build.flag("/fp:precise");
    } else {
        build.std("c99").flag("-ffp-contract=off");
    }

    build.compile("nrl_dmr");

    if std::env::var_os("CARGO_CFG_UNIX").is_some() {
        println!("cargo:rustc-link-lib=m");
    }
    println!("cargo:rerun-if-changed=native/dmr");
}

fn main() {
    compile_dmr_vocoder();

    // MAS 构建（无 updater feature）不加载 updater capability，
    // 否则 tauri-build ACL 会因插件缺失而报 "Permission updater:default not found"
    #[cfg(feature = "updater")]
    let attributes = tauri_build::Attributes::new().capabilities_path_pattern("./capabilities/**/*");
    #[cfg(not(feature = "updater"))]
    let attributes = tauri_build::Attributes::new().capabilities_path_pattern("./capabilities/base/*");
    println!("cargo:rerun-if-changed=capabilities");
    tauri_build::try_build(attributes).expect("tauri-build failed");
}
