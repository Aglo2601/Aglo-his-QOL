//! A line under each enchantment in an item's tooltip saying what it does.
use mod_api::{prelude::*, *};

/// Longest line before it wraps, in pixels.
const WIDTH: i32 = 200;
/// `rgba`'s packing keeps a text's own colour with this.
const OWN_COLOR: u32 = u32::MAX;

/// The description's translation key: ours for vanilla's, else the one enchantment mods ship.
fn describe(host: &dyn ClientHost, id: &str) -> Option<String> {
    let (space, path) = id.split_once(':').unwrap_or(("minecraft", id));
    host.translate(&format!("pocketkit.enchantment.{space}.{path}"))
        .or_else(|| host.translate(&format!("enchantment.{space}.{path}.desc")))
}

/// Whether a tooltip line is this enchantment's: its name, alone or with a level after it.
pub fn is_line_of(line: &str, name: &str) -> bool {
    line.trim()
        .strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || (rest.starts_with(' ') && rest.trim().len() <= 6))
}

pub fn tooltip(host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
    let mut wanted = event.stack.enchantments();
    wanted.extend(event.stack.stored_enchantments());
    if wanted.is_empty() {
        return;
    }
    let known = host.enchantments();
    for (id, _) in wanted {
        let Some(info) = known.iter().find(|e| e.id == id) else { continue };
        let Some(description) = describe(host, &id) else { continue };
        let Ok(name) = ClientTextClientHost::text_string(host, &info.description) else { continue };
        // The first line is the item's own name.
        let line = event.lines.iter().enumerate().skip(1).find_map(|(i, (text, _))| {
            let text = ClientTextClientHost::text_string(host, text).ok()?;
            is_line_of(&text, &name).then_some(i)
        });
        let Some(line) = line else { continue };
        let text = Text::literal(description);
        let rows = host.text_split(&text, WIDTH).unwrap_or_else(|_| vec![text]);
        for (i, row) in rows.into_iter().enumerate() {
            let mut indented = Text::literal("  ").append(row);
            indented.style.color = Some("dark_gray".into());
            event.lines.insert(line + 1 + i, (indented, OWN_COLOR));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_line_of;

    #[test]
    fn finds_an_enchantments_line_by_its_name() {
        assert!(is_line_of("Sharpness V", "Sharpness"));
        assert!(is_line_of("Mending", "Mending"));
        assert!(is_line_of("Tranchant III", "Tranchant"));
        assert!(!is_line_of("Protection contre le feu IV", "Protection"));
        assert!(!is_line_of("Fire Protection IV", "Protection"));
    }
}
