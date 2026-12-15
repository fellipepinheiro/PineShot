// Gera o ícone .ico a partir do logo desenhado em código e o embute no executável (Windows).

#[path = "src/logo.rs"]
mod logo;

use std::{env, fs::File, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=src/logo.rs");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("pineshot.ico");
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for s in [16u32, 24, 32, 48, 64, 128, 256] {
        let img = ico::IconImage::from_rgba_data(s, s, logo::logo_rgba(s));
        dir.add_entry(ico::IconDirEntry::encode(&img).expect("encode icon"));
    }
    dir.write(File::create(&out).expect("create ico")).expect("write ico");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(out.to_str().unwrap());
    res.set("ProductName", "PineShot");
    res.set("FileDescription", "PineShot - Captura de tela");
    res.set("CompanyName", "Pinheiro Solucoes");
    res.set("LegalCopyright", "(c) 2026 Pinheiro Solucoes");
    if let Err(e) = res.compile() {
        println!("cargo:warning=Nao foi possivel embutir o icone/recursos: {e}");
    }
}
