fn main() {
    slint_build::compile_with_config(
        "ui/sim.slint",
        slint_build::CompilerConfiguration::new()
            .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer)
            // Element ids and types for the UI tests' `ElementHandle`
            // queries (t-244); the simulator is a host tool.
            .with_debug_info(true),
    )
    .expect("compile ui/sim.slint");
}
