// The name this modified version of Arke goes by. Used by `build.rs`, which packs the interface
// texts with it: `locales/*.yml` stay as Arke has them, so a new release of it merges without
// conflicts. `tools/name.py` does the same to the texts of the other crates.

/// Texts about Arke itself: its Linux packages.
const ABOUT_ARKE: [&str; 1] = ["settings.service_from_config"];

/// `text` of `key` in `language` with the name Lens. Folders (`...\Programs\Arke`) are
/// called Smooth Lens.
pub(crate) fn named(language: &str, key: &str, text: &str) -> String {
    if ABOUT_ARKE.contains(&key) {
        return text.to_owned();
    }
    let text = &text.replace("arke.exe", "lens.exe");
    // Arke starts with a vowel, Lens doesn't.
    let before: &[(&str, &str)] = match language {
        "en" => &[("an Arke", "a Arke")],
        "fr" => &[
            ("d'Arke", "de Arke"),
            ("qu'Arke", "que Arke"),
            ("l'Arke", "le Arke"),
            ("d’Arke", "de Arke"),
            ("qu’Arke", "que Arke"),
            ("l’Arke", "le Arke"),
        ],
        "it" => &[
            ("ad Arke", "a Arke"),
            ("d'Arke", "di Arke"),
            ("l'Arke", "il Arke"),
            ("d’Arke", "di Arke"),
            ("l’Arke", "il Arke"),
        ],
        _ => &[],
    };
    let text = before
        .iter()
        .fold(text.to_owned(), |text, (from, to)| text.replace(from, to));
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text.as_str();
    while let Some(at) = rest.find("Arke") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let folder = out.ends_with('\\');
        out.push_str(if folder { "Smooth Lens" } else { "Lens" });
        rest = &tail["Arke".len()..];
    }
    out.push_str(rest);
    out
}
