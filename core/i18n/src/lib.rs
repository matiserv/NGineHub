//! Kompilator sprawdza klucze i argumenty formatowania we wszystkich językach.
//! Nie parsujemy JSON przy uruchamianiu programu.
use proc_macro2::TokenStream;
use quote::quote;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use syn::{
    LitStr,
    parse::{Parse, ParseStream},
};

type Catalog = BTreeMap<String, String>;

fn load(files: &[&str]) -> Catalog {
    let mut result = Catalog::new();
    for json in files {
        let entries: Catalog = serde_json::from_str(json).expect("Błędny słownik i18n");
        for (key, value) in entries {
            assert!(
                !value.is_empty() && result.insert(key.clone(), value).is_none(),
                "{key}"
            );
        }
    }
    result
}

fn catalogs() -> &'static [Catalog; 4] {
    static ALL: OnceLock<[Catalog; 4]> = OnceLock::new();
    macro_rules! read {
        ($lang:literal, $($part:literal),+) => {
            load(&[$(include_str!(concat!("../../runtime/i18n/", $lang, "/", $part, ".json"))),+])
        };
    }
    macro_rules! languages {
        ($($lang:literal),+) => {
            [$(read!(
                $lang, "hub", "moments", "osd", "mobile", "mobile_devices", "mobile_system", "steel", "life", "hyper", "tray", "oled", "layout", "ambient", "analog",
                "razer", "razer_strip", "diagnostics", "binding_editor", "profiles", "global", "game_profiles", "studio", "zone_aliases",
                "device", "nubi", "dark", "genesis", "asus", "corsair", "corsair_nodes", "corsair_link", "argb", "ports", "lights",
                "alerts", "remote", "scripts", "network", "wooting", "via", "roccat", "endorfy", "coolermaster", "msi", "aim", "pad", "rgbngine"
            )),+]
        };
    }
    ALL.get_or_init(|| languages!("pl", "en", "de", "fr"))
}

struct Translation {
    key: LitStr,
    args: TokenStream,
}

impl Parse for Translation {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Ok(Self {
            key: input.parse()?,
            args: input.parse()?,
        })
    }
}

/// t!("hub.title") zwraca &str. Dla wzorca t!("hub.version", value)
/// wywołuje format! tylko w wybranym języku.
#[proc_macro]
pub fn t(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let Translation { key, args } = syn::parse_macro_input!(input as Translation);
    let mut expressions = Vec::new();
    for catalog in catalogs() {
        let Some(value) = catalog.get(&key.value()) else {
            return syn::Error::new(key.span(), format!("Brakuje tłumaczenia {}", key.value()))
                .to_compile_error()
                .into();
        };
        let text = LitStr::new(value, key.span());
        expressions.push(if value.contains('{') || !args.is_empty() {
            quote!(format!(#text #args))
        } else {
            quote!(#text)
        });
    }
    let [pl, en, de, fr] = &expressions[..] else {
        unreachable!()
    };
    quote!({
        use ::ngine_core::i18n::{Language, language};
        match language() {
            Language::Pl => #pl,
            Language::En => #en,
            Language::De => #de,
            Language::Fr => #fr,
        }
    })
    .into()
}

/// Store one stable source caption in a device snapshot. Resolve its language
/// with i18n::label when drawing, including after a live language change.
#[proc_macro]
pub fn source_label(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let labels = TokenStream::from(translations(input));
    quote!(#labels[0]).into()
}

/// All spellings of a built-in caption, for recognizing legacy OLED templates.
#[proc_macro]
pub fn translations(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let key = syn::parse_macro_input!(input as LitStr);
    let mut values = Vec::new();
    for catalog in catalogs() {
        let Some(value) = catalog.get(&key.value()) else {
            return syn::Error::new(key.span(), key.value())
                .to_compile_error()
                .into();
        };
        values.push(LitStr::new(value, key.span()));
    }
    quote!([#(#values),*]).into()
}

#[test]
fn languages_have_identical_keys() {
    let first = &catalogs()[0];
    for catalog in catalogs() {
        assert!(first.keys().eq(catalog.keys()));
    }
}

/// Tabele raportów i listy trybów są stałymi, także w narzędziach bez GUI.
/// Mapowanie ich etykiet powstaje raz, przy kompilacji, bez alokacji na klatkę.
#[proc_macro]
pub fn static_labels(_: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let translations = catalogs();
    let mut seen = std::collections::BTreeSet::new();
    let entries = translations[0].iter().filter_map(|(key, pl)| {
        if pl.contains('{') || !seen.insert(pl) {
            return None;
        }
        let en = translations[1].get(key)?;
        let de = translations[2].get(key)?;
        let fr = translations[3].get(key)?;
        Some(quote!(#pl => [#pl, #en, #de, #fr],))
    });
    quote! {
        /// Używaj tylko dla stałych etykiet. Imiona, nazwy własne użytkownika
        /// i identyfikatory protokołu pozostają nienaruszone.
        pub fn label(source: &'static str) -> &'static str {
            label_in(source, language())
        }
        fn label_in(source: &'static str, selected: Language) -> &'static str {
            if selected == Language::Pl { return source; }
            let labels = match source {
                #(#entries)*
                _ => return source,
            };
            labels[selected as usize]
        }
    }
    .into()
}
