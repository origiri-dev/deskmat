fn main() {
    // Files, not pictures made at build time: those would have one fixed
    // scale, and outputs have any.
    let config = origiri_build::configure(slint_build::CompilerConfiguration::new())
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/shell.slint", config).expect("Slint compilation failed");
}
