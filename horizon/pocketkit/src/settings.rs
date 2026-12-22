//! Every switch and option of the mod, shown in Options > Mods > PocketKit > Config.
use mod_api::{
    ClientHost, Host, KeyConflictContext, KeyRegistration, Registrar, SettingKind, SettingSpec,
};

use crate::hud::{Element, Place};

pub const ID: &str = "pocketkit";

pub const MINIMAP: &str = "minimap";
pub const MAP_CORNER: &str = "minimap_corner";
pub const MAP_SIZE: &str = "minimap_size";
pub const MAP_ZOOM: &str = "minimap_zoom";
pub const MAP_ROTATE: &str = "minimap_rotate";
pub const MAP_ROUND: &str = "minimap_round";
pub const WORLD_MAP: &str = "world_map";
pub const COORDS: &str = "coordinates";
pub const COORDS_PLACE: &str = "coordinates_place";
pub const SPRINT: &str = "sprint_toggle";
pub const VEIN: &str = "veinminer";
pub const VEIN_BLOCKS: &str = "veinminer_blocks";
pub const VEIN_LIMIT: &str = "veinminer_limit";
pub const BLOCK_INFO: &str = "block_info";
pub const RECIPES: &str = "recipe_viewer";
pub const SCROLL: &str = "scroll_items";
pub const SCROLL_REVERSE: &str = "scroll_reverse";
pub const SORT: &str = "inventory_sorting";
pub const ENCHANTS: &str = "enchantment_descriptions";
pub const INFO_PLACE: &str = "block_info_place";
pub const SPRINT_TEXT: &str = "sprint_text";
pub const SPRINT_PLACE: &str = "sprint_text_place";
pub const DURABILITY: &str = "durability";
pub const DURABILITY_PLACE: &str = "durability_place";
pub const DURABILITY_PERCENT: &str = "durability_percent";
pub const ZOOM: &str = "zoom";
pub const ZOOM_LEVEL: &str = "zoom_level";

pub const KEY_SPRINT: &str = "toggle_sprint";
pub const KEY_MAP: &str = "open_map";
pub const KEY_RECIPES: &str = "show_recipes";
pub const KEY_USES: &str = "show_uses";
pub const KEY_SORT: &str = "sort";
pub const KEY_ZOOM: &str = "zoom";
pub const KEY_COORDS: &str = "toggle_coordinates";
pub const KEY_HUD: &str = "edit_hud";
pub const KEY_VEIN_ADD: &str = "veinminer_add";
pub const KEY_VEIN_REMOVE: &str = "veinminer_remove";

/// The switches, one per feature: all on when the mod is first installed.
pub const FEATURES: [&str; 12] = [
    MINIMAP, WORLD_MAP, COORDS, DURABILITY, ZOOM, SPRINT, VEIN, BLOCK_INFO, RECIPES, SCROLL, SORT, ENCHANTS,
];

pub const VEIN_LIMIT_DEFAULT: f64 = 64.0;

pub fn label(key: &str) -> String {
    format!("pocketkit.setting.{key}")
}

fn add(reg: &mut dyn Registrar, mut spec: SettingSpec, category: &str) {
    let key = spec.key.clone();
    spec.tooltip = Some(format!("pocketkit.setting.{key}.tooltip"));
    if let Err(error) = reg.register_setting(spec) {
        eprintln!("[pocketkit] setting {key}: {error}");
        return;
    }
    let _ = reg.categorize_setting(&key, &format!("pocketkit.category.{category}"));
}

fn toggle(key: &str, on: bool) -> SettingSpec {
    SettingSpec::toggle(key, label(key), on)
}

fn choice(key: &str, options: &[&str], default: usize) -> SettingSpec {
    let mut spec = toggle(key, false);
    spec.kind = SettingKind::Choice {
        options: options.iter().map(|o| format!("pocketkit.option.{o}")).collect(),
        default,
    };
    spec
}

fn range(key: &str, min: f64, max: f64, step: f64, default: f64) -> SettingSpec {
    SettingSpec::range(key, label(key), min, max, step, default)
}

pub fn register(reg: &mut dyn Registrar) {
    for key in FEATURES {
        add(reg, toggle(key, true), "features");
    }
    let corners = ["top_right", "top_left", "bottom_right", "bottom_left"];
    add(reg, choice(MAP_CORNER, &corners, 0), "minimap");
    add(reg, range(MAP_SIZE, 48.0, 160.0, 8.0, 80.0), "minimap");
    add(reg, range(MAP_ZOOM, 0.5, 4.0, 0.5, 1.0), "minimap");
    add(reg, toggle(MAP_ROTATE, false), "minimap");
    add(reg, toggle(MAP_ROUND, false), "minimap");
    let places = Place::ALL.map(|(_, name)| name);
    add(reg, choice(COORDS_PLACE, &places, 0), "hud");
    add(reg, choice(INFO_PLACE, &places, 0), "hud");
    add(reg, choice(DURABILITY_PLACE, &places, 7), "hud");
    add(reg, toggle(DURABILITY_PERCENT, false), "hud");
    add(reg, toggle(SPRINT_TEXT, true), "hud");
    add(reg, choice(SPRINT_PLACE, &places, 7), "hud");
    add(reg, range(ZOOM_LEVEL, 2.0, 10.0, 1.0, crate::zoom::LEVEL_DEFAULT), "zoom");
    add(reg, toggle(SCROLL_REVERSE, true), "scrolling");
    add(reg, choice(VEIN_BLOCKS, &["ores_logs", "any_block"], 0), "veinminer");
    add(reg, range(VEIN_LIMIT, 8.0, 256.0, 8.0, VEIN_LIMIT_DEFAULT), "veinminer");

    use KeyConflictContext::{Gui, InGame};
    for (id, key, context) in [
        (KEY_SPRINT, "key.keyboard.v", InGame),
        (KEY_MAP, "key.keyboard.m", InGame),
        (KEY_ZOOM, "key.keyboard.z", InGame),
        (KEY_COORDS, "key.keyboard.h", InGame),
        // Unbound until the player picks keys for them.
        (KEY_HUD, "key.keyboard.unknown", InGame),
        (KEY_VEIN_ADD, "key.keyboard.unknown", InGame),
        (KEY_VEIN_REMOVE, "key.keyboard.unknown", InGame),
        (KEY_RECIPES, "key.keyboard.r", Gui),
        (KEY_USES, "key.keyboard.u", Gui),
        (KEY_SORT, "key.mouse.middle", Gui),
    ] {
        reg.register_key_mapping(
            KeyRegistration::new(id, key)
                .label(&format!("pocketkit.key.{id}"))
                .category("pocketkit.category.keys")
                .context(context),
        );
    }
}

/// The position picked in Config for a part of the display, in `Place::ALL`.
pub fn place_index(host: &dyn ClientHost, element: Element) -> usize {
    let chosen = host.setting_choice(element.place()).map(|n| n as usize);
    chosen.filter(|&n| n < Place::ALL.len()).unwrap_or(element.default_place())
}

/// Whether a feature is on, on the client.
pub fn on(host: &dyn ClientHost, key: &str) -> bool {
    host.setting_bool(key).unwrap_or(true)
}

/// A setting read on the server side, where the typed client reads aren't available.
pub fn server_value(host: &dyn Host, key: &str) -> Option<String> {
    host.setting(ID, key)
}

pub fn text(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

/// `text` with each `%s` replaced in order.
pub fn text_with(host: &dyn ClientHost, key: &str, args: &[&str]) -> String {
    fill(&text(host, key), args)
}

pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut parts = template.split("%s");
    out.push_str(parts.next().unwrap_or_default());
    for (i, part) in parts.enumerate() {
        out.push_str(args.get(i).copied().unwrap_or_default());
        out.push_str(part);
    }
    out
}
