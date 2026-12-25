//! Configure linker flags for building the Node-API cdylib on macOS.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-cdylib-link-arg=-undefined");
        println!("cargo:rustc-cdylib-link-arg=dynamic_lookup");
        // Without a name of its own, a library names the folder that it was built in.
        println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/hgvs_sh.node");
    }
}
