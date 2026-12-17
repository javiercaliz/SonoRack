//! Incrusta el ícono y los datos del programa en el .exe (los ve el Explorador de Windows).

fn main() {
    println!("cargo:rerun-if-changed=assets/sonorack.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/sonorack.ico")
            .set("ProductName", "SonoRack")
            .set("FileDescription", "SonoRack - rack de efectos de voz para practicar canto")
            .set("LegalCopyright", "Gratis · SonoRack");
        if let Err(e) = res.compile() {
            // Sin el compilador de recursos el programa igual funciona, sólo sin ícono en el .exe.
            println!("cargo:warning=No se pudo incrustar el ícono: {e}");
        }
    }
}
