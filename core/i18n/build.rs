fn main() {
    // The proc macro embeds catalogues from a sibling package. Rebuild the
    // macro even when a translator only changed a JSON file in ngine-core.
    println!("cargo::rerun-if-changed=../runtime/i18n");
}
