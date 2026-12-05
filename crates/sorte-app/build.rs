fn main() {
    // Element ids and type names for the UI tests' searches (i-slint-backend-testing's
    // ElementHandle), only in dev and test builds: release builds stay unchanged.
    let debug_info = std::env::var("PROFILE").as_deref() == Ok("debug");
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("translations")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_debug_info(debug_info);
    slint_build::compile_with_config("ui/main.slint", config).expect("compile Slint UI");
}
