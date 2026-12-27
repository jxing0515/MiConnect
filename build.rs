use resvg::{tiny_skia, usvg};
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.svg");
    println!("cargo:rerun-if-changed=assets/windows.rc");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let svg = usvg::Tree::from_data(include_bytes!("assets/icon.svg"), &usvg::Options::default())
        .unwrap();
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    // ICO directory followed by lossless PNG frames, all from the same source.
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut payload = Vec::new();
    let header = 6 + sizes.len() * 16;
    for side in sizes {
        let mut pixmap = tiny_skia::Pixmap::new(side, side).unwrap();
        let scale = side as f32 / svg.size().width();
        resvg::render(
            &svg,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        let png = pixmap.encode_png().unwrap();
        if side == 32 {
            fs::write(out.join("tray.png"), &png).unwrap();
        }
        ico.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(((header + payload.len()) as u32).to_le_bytes());
        payload.extend(png);
    }
    ico.extend(payload);
    let path = out.join("MiConnect.ico");
    fs::write(&path, ico).unwrap();
    let rc = include_str!("assets/windows.rc")
        .replace("@ICON@", &path.to_string_lossy().replace('\\', "/"))
        .replace("@VERSION@", env!("CARGO_PKG_VERSION"))
        .replace(
            "@COMPONENTS@",
            &format!(
                "{},{},{},0",
                env!("CARGO_PKG_VERSION_MAJOR"),
                env!("CARGO_PKG_VERSION_MINOR"),
                env!("CARGO_PKG_VERSION_PATCH")
            ),
        );
    let file = out.join("branding.rc");
    fs::write(&file, rc).unwrap();
    embed_resource::compile_for(file, ["MiConnect"], embed_resource::NONE)
        .manifest_required()
        .expect("Windows SDK resource compiler required");
}
