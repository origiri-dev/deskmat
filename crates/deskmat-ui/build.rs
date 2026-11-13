fn main() {
    let config = origiri_build::configure(slint_build::CompilerConfiguration::new())
        .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer);
    slint_build::compile_with_config("ui/main_bar.slint", config)
        .expect("Slint compilation failed");
}
