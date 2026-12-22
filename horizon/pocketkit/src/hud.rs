//! What the mod draws over the game: coordinates, the block under the crosshair, sprint.
use crate::settings::{self, BLOCK_INFO, COORDS, COORDS_PLACE};
use mod_api::{prelude::*, *};

const WHITE: u32 = 0xFFFF_FFFF;
const GREY: u32 = 0xFFAA_AAAA;
const BLUE: u32 = 0xFF55_55FF;
const GREEN: u32 = 0xFF55_FF55;
const RED: u32 = 0xFFFF_5555;
const PANEL: u32 = 0xA010_1018;
const LINE: f32 = 10.0;

/// The way a yaw faces, as a translation key's last part.
pub fn facing(yaw: f32) -> &'static str {
    const NAMES: [&str; 8] = [
        "south", "south_west", "west", "north_west", "north", "north_east", "east", "south_east",
    ];
    NAMES[((yaw.rem_euclid(360.0) / 45.0).round() as usize) % 8]
}

/// `minecraft:oak_log` as `block.minecraft.oak_log`.
pub fn name_key(kind: &str, id: &str) -> String {
    format!("{kind}.{}", id.replacen(':', ".", 1).replace('/', "."))
}

/// `my_mod` as `My Mod`, for the mod a block comes from.
pub fn title(namespace: &str) -> String {
    namespace
        .split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| w[..1].to_uppercase() + &w[1..])
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, sprinting: bool) {
    if host.debug_overlay_visible() {
        return;
    }
    let [width, _] = draw.size();
    let mut top = 3.0;
    if settings::on(host, COORDS)
        && let Some([x, y, z]) = host.local_player().and_then(|p| p.entity().position(host))
    {
        let mut line = format!("{} / {} / {}", x.floor(), y.floor(), z.floor());
        if let Some([yaw, ..]) = host.local_rotation() {
            line += "  ";
            line += &settings::text(host, &format!("pocketkit.facing.{}", facing(yaw)));
        }
        let w = draw.text_width(&line);
        let left = host.setting_choice(COORDS_PLACE) == Some(1);
        let at = if left { 4.0 } else { ((width - w) / 2.0).floor() };
        draw.fill([at - 3.0, top - 2.0, w + 6.0, 12.0], PANEL);
        draw.text(&line, [at, top], WHITE, true);
        if !left {
            top += 13.0;
        }
    }
    if settings::on(host, BLOCK_INFO) && host.current_screen().is_none() {
        block_info(host, draw, top);
    }
    if sprinting {
        let line = settings::text(host, "pocketkit.sprint.on");
        let [w, h] = draw.size();
        let x = w - draw.text_width(&line) - 4.0;
        draw.text(&line, [x, h - 12.0], GREY, true);
    }
}

/// Name, details and origin of what the crosshair is on, with its icon.
fn block_info(host: &dyn ClientHost, draw: &mut dyn DrawContext, top: f32) {
    let mut lines: Vec<(String, u32)> = Vec::new();
    let mut icon = None;
    let id = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, state, .. }) => {
            let at = [pos.x, pos.y, pos.z];
            let Some(key) = host.client_session().client_level().and_then(|l| l.block(host, at))
            else {
                return;
            };
            let id = key.id(host);
            icon = host.block_item(key);
            lines.push((settings::text(host, &name_key("block", &id)), WHITE));
            if let Some(age) = growth(host, key, state) {
                let line = settings::text_with(host, "pocketkit.info.growth", &[&age.to_string()]);
                lines.push((line, GREY));
            }
            if host.block_states().requires_correct_tool(state) == Some(true) {
                let fits = host
                    .local_held_stack(Hand::Main)
                    .is_some_and(|s| host.block_states().is_correct_tool_for_drops(state, &s) == Some(true));
                let (key, color) = if fits { ("right_tool", GREEN) } else { ("wrong_tool", RED) };
                lines.push((settings::text(host, &format!("pocketkit.info.{key}")), color));
            }
            id
        }
        Some(CrosshairTarget::Entity { entity, .. }) => {
            let Some(id) = entity.kind(host).map(|k| k.id(host)) else {
                return;
            };
            let custom = entity.custom_name(host).ok().flatten();
            let name = custom
                .and_then(|t| ClientTextClientHost::text_string(host, &t).ok())
                .unwrap_or_else(|| settings::text(host, &name_key("entity", &id)));
            lines.push((name, WHITE));
            if let Some(living) = host.living(entity)
                && let (Some(health), Some(max)) = (living.health(host), living.max_health(host))
            {
                let values = [format!("{:.0}", health.ceil()), format!("{max:.0}")];
                let line =
                    settings::text_with(host, "pocketkit.info.health", &[&values[0], &values[1]]);
                lines.push((line, RED));
            }
            id
        }
        _ => return,
    };
    lines.push((title(id.split(':').next().unwrap_or("minecraft")), BLUE));

    let pad = if icon.is_some() { 22.0 } else { 4.0 };
    let text = lines.iter().map(|(l, _)| draw.text_width(l)).fold(0.0, f32::max);
    let (w, h) = (pad + text + 4.0, lines.len() as f32 * LINE + 5.0);
    let [width, _] = draw.size();
    let x = ((width - w) / 2.0).floor();
    draw.fill([x, top, w, h], PANEL);
    if let Some(item) = icon {
        draw.item(item, [x + 3.0, top + ((h - 16.0) / 2.0).floor()], 16.0);
    }
    for (i, (line, color)) in lines.iter().enumerate() {
        draw.text(line, [x + pad, top + 3.0 + i as f32 * LINE], *color, true);
    }
}

/// How grown a crop is, in percent.
fn growth(host: &dyn ClientHost, block: BlockKey, state: BlockState) -> Option<u32> {
    if host.block_in_tag(block, "minecraft:crops") != Some(true) {
        return None;
    }
    let text = host.block_state_string(state)?;
    let age = property(&text, "age")?.parse::<u32>().ok()?;
    let max = host
        .block_states()
        .definition(block)?
        .into_iter()
        .find(|p| p.name == "age")?
        .values
        .iter()
        .filter_map(|v| v.parse::<u32>().ok())
        .max()?;
    (max > 0).then(|| age * 100 / max)
}

/// `age` in `minecraft:wheat[age=3]`.
pub fn property<'a>(state: &'a str, name: &str) -> Option<&'a str> {
    let (_, list) = state.split_once('[')?;
    list.trim_end_matches(']').split(',').find_map(|p| {
        let (key, value) = p.split_once('=')?;
        (key == name).then_some(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaw_names_the_way_the_player_faces() {
        let ways = [0.0, 90.0, 180.0, -180.0, -90.0, 359.0, 45.0].map(facing);
        assert_eq!(ways, ["south", "west", "north", "north", "east", "south", "south_west"]);
    }

    #[test]
    fn ids_become_translation_keys_and_titles() {
        assert_eq!(name_key("block", "minecraft:oak_log"), "block.minecraft.oak_log");
        assert_eq!(title("my_cool-mod"), "My Cool Mod");
        assert_eq!(property("minecraft:wheat[age=3,x=y]", "age"), Some("3"));
        assert_eq!(property("minecraft:stone", "age"), None);
    }
}
