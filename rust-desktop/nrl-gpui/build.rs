fn main() {
    println!("cargo:rerun-if-changed=../../docs/manual.html");
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=assets/app.rc");
        println!("cargo:rerun-if-changed=assets/nrl_logo.ico");
        embed_resource::compile("assets/app.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
