//! What the mod draws over the game: coordinates, the block under the crosshair, durability and
//! sprint. Each is a widget in one of eight places; widgets in the same place stack up.
use crate::durability;
use crate::editor::Spots;
use crate::settings::{self, BLOCK_INFO, COORDS, COORDS_PLACE, INFO_PLACE, SPRINT_PLACE, SPRINT_TEXT};
use crate::settings::{DURABILITY, DURABILITY_PLACE, MAP_CORNER, MAP_SIZE, MINIMAP};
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

/// Where a widget can sit, in the order the settings list them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    TopCenter,
    TopLeft,
    TopRight,
    MiddleLeft,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Place {
    pub const ALL: [(Self, &str); 8] = [
        (Self::TopCenter, "top_center"),
        (Self::TopLeft, "top_left"),
        (Self::TopRight, "top_right"),
        (Self::MiddleLeft, "middle_left"),
        (Self::MiddleRight, "middle_right"),
        (Self::BottomLeft, "bottom_left"),
        (Self::BottomCenter, "bottom_center"),
        (Self::BottomRight, "bottom_right"),
    ];

    fn is_right(self) -> bool {
        matches!(self, Self::TopRight | Self::MiddleRight | Self::BottomRight)
    }

    fn is_center(self) -> bool {
        matches!(self, Self::TopCenter | Self::BottomCenter)
    }
}

/// The parts of the display.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Element {
    Coordinates,
    BlockInfo,
    Durability,
    Sprint,
    Minimap,
}

impl Element {
    pub const ALL: [Self; 5] =
        [Self::Coordinates, Self::BlockInfo, Self::Durability, Self::Sprint, Self::Minimap];

    /// The setting that switches it on and off.
    pub fn toggle(self) -> &'static str {
        match self {
            Self::Coordinates => COORDS,
            Self::BlockInfo => BLOCK_INFO,
            Self::Durability => DURABILITY,
            Self::Sprint => SPRINT_TEXT,
            Self::Minimap => MINIMAP,
        }
    }

    /// The setting for its position.
    pub fn place(self) -> &'static str {
        match self {
            Self::Coordinates => COORDS_PLACE,
            Self::BlockInfo => INFO_PLACE,
            Self::Durability => DURABILITY_PLACE,
            Self::Sprint => SPRINT_PLACE,
            Self::Minimap => MAP_CORNER,
        }
    }

    /// Its first position, in `Place::ALL`. The minimap has corners of its own.
    pub fn default_place(self) -> usize {
        match self {
            Self::Durability | Self::Sprint => 7,
            _ => 0,
        }
    }
}

pub struct Row {
    pub stack: Option<ItemStack>,
    pub text: String,
    pub color: u32,
}

impl Row {
    fn line(text: String, color: u32) -> Self {
        Self { stack: None, text, color }
    }

    fn height(&self) -> f32 {
        if self.stack.is_some() { 17.0 } else { LINE }
    }
}

pub struct Widget {
    pub element: Element,
    /// One icon left of all the rows.
    pub icon: Option<ItemKey>,
    pub rows: Vec<Row>,
    /// Draw a dark box behind it.
    pub panel: bool,
}

const PAD: f32 = 4.0;
const GAP: f32 = 2.0;

/// Where a widget is drawn, and whether its icons line up on the right.
pub struct Laid {
    pub area: [f32; 4],
    pub right: bool,
}

impl Widget {
    fn size(&self, draw: &dyn DrawContext) -> [f32; 2] {
        let row = |r: &Row| draw.text_width(&r.text) + if r.stack.is_some() { 19.0 } else { 0.0 };
        let wide = self.rows.iter().map(row).fold(0.0, f32::max);
        let icon = if self.icon.is_some() { 18.0 } else { 0.0 };
        let high: f32 = self.rows.iter().map(Row::height).sum();
        [wide + icon + 2.0 * PAD, high.max(icon) + 4.0]
    }

    pub fn paint(&self, draw: &mut dyn DrawContext, laid: &Laid) {
        let [x, y, w, h] = laid.area;
        if self.panel {
            draw.fill([x, y, w, h], PANEL);
        }
        let mut left = x + PAD;
        if let Some(item) = self.icon {
            draw.item(item, [x + 3.0, y + ((h - 16.0) / 2.0).floor()], 16.0);
            left += 18.0;
        }
        let mut top = y + 2.0;
        for row in &self.rows {
            let middle = top + ((row.height() - 8.0) / 2.0).floor();
            match &row.stack {
                // Item icons line up at the screen's edge.
                Some(stack) if laid.right => {
                    let icon = x + w - PAD - 16.0;
                    draw.gui_draw_item_with(stack, [icon, top], None);
                    let text = icon - 3.0 - draw.text_width(&row.text);
                    draw.text(&row.text, [text, middle], row.color, true);
                }
                Some(stack) => {
                    draw.gui_draw_item_with(stack, [left, top], None);
                    draw.text(&row.text, [left + 19.0, middle], row.color, true);
                }
                None => draw.text(&row.text, [left, middle], row.color, true),
            }
            top += row.height();
        }
    }
}

/// Where widgets of these sizes go, in order, `taken` being the height already used at each
/// place's edge (by the minimap). Those in one place stack away from that edge.
pub fn arrange(
    widgets: &[(Place, [f32; 2])],
    [width, height]: [f32; 2],
    taken: impl Fn(Place) -> f32,
) -> Vec<[f32; 2]> {
    let before = |n: usize| -> f32 {
        let place = widgets[n].0;
        widgets[..n].iter().filter(|w| w.0 == place).map(|w| w.1[1] + GAP).sum()
    };
    let whole = |place: Place| -> f32 {
        widgets.iter().filter(|w| w.0 == place).map(|w| w.1[1] + GAP).sum()
    };
    widgets
        .iter()
        .enumerate()
        .map(|(n, &(place, [w, h]))| {
            let x = if place.is_center() {
                ((width - w) / 2.0).floor()
            } else if place.is_right() {
                width - w - 1.0
            } else {
                1.0
            };
            let y = match place {
                Place::TopCenter | Place::TopLeft | Place::TopRight => {
                    1.0 + taken(place) + before(n)
                }
                Place::MiddleLeft | Place::MiddleRight => {
                    ((height - whole(place)) / 2.0).floor() + before(n)
                }
                // Over the hotbar, hearts and the held item's name.
                Place::BottomCenter => height - 72.0 - before(n) - h,
                Place::BottomLeft | Place::BottomRight => {
                    height - 2.0 - taken(place) - before(n) - h
                }
            };
            [x, y]
        })
        .collect()
}

/// The place the minimap takes and how far it reaches from the top or bottom edge.
fn minimap(host: &dyn ClientHost) -> Option<(Place, f32)> {
    let reach = map_size(host) + 12.0;
    settings::on(host, MINIMAP).then_some((map_place(host), reach))
}

fn map_place(host: &dyn ClientHost) -> Place {
    match host.setting_choice(MAP_CORNER) {
        Some(1) => Place::TopLeft,
        Some(2) => Place::BottomRight,
        Some(3) => Place::BottomLeft,
        _ => Place::TopRight,
    }
}

fn map_size(host: &dyn ClientHost) -> f32 {
    host.setting_f64(MAP_SIZE).unwrap_or(80.0) as f32
}

/// About where the game draws the minimap.
pub fn minimap_box(host: &dyn ClientHost, [width, height]: [f32; 2]) -> [f32; 4] {
    let (place, size, margin) = (map_place(host), map_size(host), 4.0);
    let x = if place.is_right() { width - margin - size } else { margin };
    let top = matches!(place, Place::TopLeft | Place::TopRight);
    [x, if top { margin } else { height - margin - size }, size, size]
}

/// Dragged widgets go to their spot, the others to the place picked in Config.
pub fn lay_out(
    host: &dyn ClientHost,
    draw: &dyn DrawContext,
    widgets: &[Widget],
    spots: &Spots,
) -> Vec<Laid> {
    let screen = draw.size();
    let sizes: Vec<_> = widgets.iter().map(|w| w.size(draw)).collect();
    let bases: Vec<_> = widgets.iter().map(|w| settings::place_index(host, w.element)).collect();
    let free: Vec<_> = widgets.iter().zip(&bases).map(|(w, b)| spots.get(w.element, *b)).collect();
    let placed: Vec<_> = (0..widgets.len())
        .filter(|&n| free[n].is_none())
        .map(|n| (Place::ALL[bases[n]].0, sizes[n]))
        .collect();
    let map = minimap(host);
    let taken = |place| map.filter(|m| m.0 == place).map_or(0.0, |m| m.1);
    let mut arranged = placed.iter().zip(arrange(&placed, screen, taken));
    let lay = |(free, [w, h]): (Option<[f32; 2]>, [f32; 2])| match free {
        Some([across, down]) => {
            let x = (across * (screen[0] - w).max(0.0)).round();
            let y = (down * (screen[1] - h).max(0.0)).round();
            Laid { area: [x, y, w, h], right: x + w / 2.0 > screen[0] / 2.0 }
        }
        None => match arranged.next() {
            Some(((place, _), [x, y])) => Laid { area: [x, y, w, h], right: place.is_right() },
            None => Laid { area: [0.0, 0.0, w, h], right: false },
        },
    };
    free.into_iter().zip(sizes).map(lay).collect()
}

pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, sprinting: bool, spots: &Spots) {
    if host.debug_overlay_visible() {
        return;
    }
    let mut widgets = Vec::new();
    if settings::on(host, COORDS) {
        widgets.extend(coordinates(host));
    }
    if settings::on(host, BLOCK_INFO) && host.current_screen().is_none() {
        widgets.extend(block_info(host));
    }
    if settings::on(host, DURABILITY) {
        widgets.push(durability::widget(host));
    }
    if sprinting && settings::on(host, SPRINT_TEXT) {
        widgets.push(sprint(host));
    }
    widgets.retain(|w| !w.rows.is_empty());
    let laid = lay_out(host, draw, &widgets, spots);
    for (widget, laid) in widgets.iter().zip(&laid) {
        widget.paint(draw, laid);
    }
}

/// Every widget for the editor, also those off or with nothing to show right now. Those that
/// are off come last, so they don't push the others away.
pub fn examples(host: &dyn ClientHost) -> Vec<Widget> {
    let line = |text: &str, color| Row::line(text.to_owned(), color);
    let coordinates = coordinates(host).unwrap_or_else(|| Widget {
        element: Element::Coordinates,
        icon: None,
        rows: vec![line("0 / 64 / 0", WHITE)],
        panel: true,
    });
    let stone = Widget {
        element: Element::BlockInfo,
        icon: Identifier::parse("minecraft:stone").ok().and_then(|id| host.item_key(&id)),
        rows: vec![
            Row::line(settings::text(host, "block.minecraft.stone"), WHITE),
            Row::line(settings::text(host, "pocketkit.info.right_tool"), GREEN),
            line("Minecraft", BLUE),
        ],
        panel: true,
    };
    let mut durability = durability::widget(host);
    if durability.rows.is_empty() {
        durability.rows = durability::example(host);
    }
    let mut all = vec![coordinates, stone, durability, sprint(host)];
    all.sort_by_key(|w| !settings::on(host, w.element.toggle()));
    all
}

fn sprint(host: &dyn ClientHost) -> Widget {
    let rows = vec![Row::line(settings::text(host, "pocketkit.sprint.on"), GREY)];
    Widget { element: Element::Sprint, icon: None, rows, panel: false }
}

fn coordinates(host: &dyn ClientHost) -> Option<Widget> {
    let [x, y, z] = host.local_player()?.entity().position(host)?;
    let mut line = format!("{} / {} / {}", x.floor(), y.floor(), z.floor());
    if let Some([yaw, ..]) = host.local_rotation() {
        line += "  ";
        line += &settings::text(host, &format!("pocketkit.facing.{}", facing(yaw)));
    }
    let rows = vec![Row::line(line, WHITE)];
    Some(Widget { element: Element::Coordinates, icon: None, rows, panel: true })
}

/// Name, details and origin of what the crosshair is on, with its icon.
fn block_info(host: &dyn ClientHost) -> Option<Widget> {
    let mut lines: Vec<(String, u32)> = Vec::new();
    let mut icon = None;
    let id = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, state, .. }) => {
            let at = [pos.x, pos.y, pos.z];
            let Some(key) = host.client_session().client_level().and_then(|l| l.block(host, at))
            else {
                return None;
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
                return None;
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
        _ => return None,
    };
    lines.push((title(id.split(':').next().unwrap_or("minecraft")), BLUE));

    let rows = lines.into_iter().map(|(text, color)| Row::line(text, color)).collect();
    Some(Widget { element: Element::BlockInfo, icon, rows, panel: true })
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

    #[test]
    fn widgets_in_one_place_stack_without_overlapping() {
        let screen = [427.0, 240.0];
        for (place, _) in Place::ALL {
            let sizes = [(place, [80.0, 14.0]), (place, [60.0, 40.0]), (place, [30.0, 14.0])];
            let at = arrange(&sizes, screen, |_| 0.0);
            let spans: Vec<_> = (0..3).map(|n| (at[n][1], at[n][1] + sizes[n].1[1])).collect();
            for (n, a) in spans.iter().enumerate() {
                assert!(a.0 >= 0.0 && a.1 <= screen[1], "{place:?}");
                assert!(at[n][0] >= 0.0 && at[n][0] + sizes[n].1[0] <= screen[0], "{place:?}");
                assert!(spans[..n].iter().all(|b| a.1 <= b.0 || b.1 <= a.0), "{place:?}");
            }
        }
    }

    #[test]
    fn widgets_make_room_for_the_minimap() {
        let sizes = [(Place::TopRight, [80.0, 14.0]), (Place::BottomRight, [80.0, 14.0])];
        let at = arrange(&sizes, [427.0, 240.0], |p| if p == Place::TopRight { 92.0 } else { 0.0 });
        assert!(at[0][1] >= 92.0);
        assert_eq!(at[1][1], 224.0);
    }
}
