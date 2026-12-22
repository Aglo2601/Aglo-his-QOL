//! English and French must both name everything the mod shows.
use std::collections::BTreeMap;

fn lang(text: &str) -> BTreeMap<String, String> {
    serde_like(text)
}

/// The language files are one `"key": "value"` per line.
fn serde_like(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim().trim_end_matches(',');
            let (key, value) = l.strip_prefix('"')?.split_once("\": \"")?;
            Some((key.to_owned(), value.strip_suffix('"')?.to_owned()))
        })
        .collect()
}

#[test]
fn both_languages_have_every_key_with_the_same_arguments() {
    let en = lang(include_str!("../assets/pocketkit/lang/en_us.json"));
    let fr = lang(include_str!("../assets/pocketkit/lang/fr_fr.json"));
    assert_eq!(en.keys().collect::<Vec<_>>(), fr.keys().collect::<Vec<_>>());
    for (key, text) in &en {
        assert_eq!(text.matches("%s").count(), fr[key].matches("%s").count(), "{key}");
        assert!(!fr[key].is_empty(), "{key}");
    }
    for feature in crate::settings::FEATURES {
        assert!(en.contains_key(&crate::settings::label(feature)), "{feature}");
    }
    for (_, place) in crate::hud::Place::ALL {
        assert!(en.contains_key(&format!("pocketkit.option.{place}")), "{place}");
    }
    // Every full key written in the code exists.
    for source in [
        include_str!("hud.rs"),
        include_str!("editor.rs"),
        include_str!("lib.rs"),
        include_str!("vein_blocks.rs"),
        include_str!("worldmap.rs"),
        include_str!("recipes.rs"),
        include_str!("settings.rs"),
    ] {
        for part in source.split("\"pocketkit.").skip(1) {
            let key = format!("pocketkit.{}", part.split('"').next().unwrap());
            assert!(key.contains('{') || en.contains_key(&key), "{key} is missing");
        }
    }
}

#[test]
fn arguments_fill_in_order() {
    assert_eq!(crate::settings::fill("%s / %s", &["1", "2"]), "1 / 2");
    assert_eq!(crate::settings::fill("%s%", &["50"]), "50%");
}
