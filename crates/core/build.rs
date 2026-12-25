fn main() {
    // intel_tex_2 0.5.0 links a prebuilt C++ static archive (ispc_texcomp_astc)
    // but does not link libstdc++ on Linux, causing undefined __gxx_personality_v0.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-lib=dylib=stdc++");
    }
}
