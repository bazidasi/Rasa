use std::env;
use std::path::PathBuf;

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));

    if target_os == "windows" {
        windows_resources(&manifest_dir);
    }

    // Проверяем наличие сжатых моделей до этапа компиляции include_bytes!.
    let models_dir = manifest_dir.join("assets").join("models");
    let required = ["en-fa.tzf.gz", "silero_vad.onnx.gz"];
    for file in required {
        let path = models_dir.join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        if !path.is_file() {
            panic!(
                "Отсутствует файл модели {}. Запустите: powershell -NoProfile -ExecutionPolicy Bypass -File .\\scripts\\fetch-models.ps1",
                path.display()
            );
        }
    }
}

#[cfg(target_os = "windows")]
fn windows_resources(manifest_dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=assets/dictor.ico");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    // Generate the version resource from Cargo.toml so the exe file version
    // always matches the release (a stale hardcoded version made updated
    // installs still report the old version in Windows file properties).
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut nums: Vec<&str> = version.split('.').collect();
    while nums.len() < 3 { nums.push("0"); }
    let icon = manifest_dir.join("assets").join("dictor.ico");
    let rc = format!(
        "#include <winver.h>\n101 ICON \"{icon}\"\n1 VERSIONINFO\nFILEVERSION {a},{b},{c},0\nPRODUCTVERSION {a},{b},{c},0\nFILEOS VOS_NT_WINDOWS32\nFILETYPE VFT_APP\nBEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n  BLOCK \"040904B0\"\n  BEGIN\n   VALUE \"FileDescription\", \"Rasa\"\n   VALUE \"OriginalFilename\", \"rasa.exe\"\n   VALUE \"ProductName\", \"Rasa\"\n   VALUE \"FileVersion\", \"{version}\"\n   VALUE \"ProductVersion\", \"{version}\"\n  END\n END\n BLOCK \"VarFileInfo\"\n BEGIN\n  VALUE \"Translation\", 0x0409, 1200\n END\nEND\n",
        icon = icon.display().to_string().replace('\\', "/"),
        a = nums[0], b = nums[1], c = nums[2],
    );
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let rc_path = out_dir.join("rasa.rc");
    std::fs::write(&rc_path, rc).expect("write generated version resource");
    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_required()
        .expect("compile Rasa icon and version resource");

    // Встраиваем Windows-манифест (Common Controls v6 + PerMonitorV2 DPI).
    let manifest = manifest_dir.join("assets").join("app.manifest");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifest.display()
    );
}

#[cfg(not(target_os = "windows"))]
fn windows_resources(_manifest_dir: &std::path::Path) {}
