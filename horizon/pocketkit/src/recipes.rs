//! The recipe viewer: every item beside the inventory with a search box, how to make each one,
//! what it is used in, and "+" to fill the crafting grid.
use crate::settings::{self, ID, KEY_RECIPES, KEY_USES, RECIPES};
use mod_api::*;

/// Most recipes the game's panel takes at once, and most stacks a slot cycles through.
const MOST_RECIPES: usize = 256;
const MOST_STACKS: usize = 64;

/// Recipe types in tab order, each with the block that makes it.
const STATIONS: [(&str, &str); 8] = [
    ("minecraft:crafting", "minecraft:crafting_table"),
    ("minecraft:smelting", "minecraft:furnace"),
    ("minecraft:blasting", "minecraft:blast_furnace"),
    ("minecraft:smoking", "minecraft:smoker"),
    ("minecraft:campfire_cooking", "minecraft:campfire"),
    ("minecraft:stonecutting", "minecraft:stonecutter"),
    ("minecraft:smithing", "minecraft:smithing_table"),
    ("minecraft:brewing", "minecraft:brewing_stand"),
];

struct Item {
    stack: Stack,
    /// Lower-case name and id, for the search.
    name: String,
    id: String,
}

struct Entry {
    id: String,
    station: usize,
    layout: RecipeLayout,
    size: (u32, u32),
    slots: Vec<Vec<Stack>>,
    result: Stack,
    note: String,
}

#[derive(Clone)]
struct Page {
    item: ItemKey,
    uses: bool,
    station: usize,
}

/// Where the open container window and the screen's edges are, for the wheel.
#[derive(Clone, Copy)]
pub struct Place {
    pub window: [f32; 4],
    pub screen: [f32; 2],
}

#[derive(Default)]
pub struct Viewer {
    items: Vec<Item>,
    entries: Vec<Entry>,
    query: String,
    /// Indices into `items` the search lets through, and how many the wheel scrolled past.
    found: Vec<usize>,
    offset: usize,
    history: Vec<Page>,
    /// The recipes on screen, as indices into `entries`.
    shown: Vec<usize>,
    language: String,
    ready: bool,
    pub place: Option<Place>,
}

/// Whether an item answers a search: every word in its name or id, `@word` in its mod's.
pub fn matches(query: &str, name: &str, id: &str) -> bool {
    query.to_lowercase().split_whitespace().all(|word| match word.strip_prefix('@') {
        Some(space) => id.split(':').next().is_some_and(|n| n.contains(space)),
        None => name.contains(word) || id.contains(word),
    })
}

/// How many columns the game's classic panel has beside this window (0: no room for it).
pub fn columns(place: Place) -> usize {
    let left = place.window[0] + place.window[2] + 2.0;
    let columns = ((place.screen[0] - 2.0 - left) / 18.0).floor().max(0.0) as usize;
    if columns < 2 { 0 } else { columns.min(12) }
}

/// `{"a":1,b:[2,3]}` as the component list `[a=1,b=[2,3]]` the panel reads.
pub fn component_list(snbt: &str) -> Option<String> {
    let body = snbt.trim().strip_prefix('{')?.strip_suffix('}')?;
    let (mut parts, mut depth, mut quote, mut escaped, mut start) = (Vec::new(), 0, None, false, 0);
    for (i, c) in body.char_indices() {
        match (quote, c) {
            (Some(_), _) if escaped => escaped = false,
            (Some(_), '\\') => escaped = true,
            (Some(q), _) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{' | '[') => depth += 1,
            (None, '}' | ']') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    let list: Option<Vec<String>> = parts
        .into_iter()
        .filter(|p| !p.trim().is_empty())
        .map(|part| {
            let part = part.trim();
            let quoted = part.strip_prefix('"').and_then(|rest| rest.split_once('"'));
            let (key, value) = match quoted {
                Some((key, rest)) => (key, rest.trim_start().strip_prefix(':')?),
                None => part.split_once(':')?,
            };
            Some(format!("{key}={}", value.trim()))
        })
        .collect();
    list.filter(|l| !l.is_empty()).map(|l| format!("[{}]", l.join(",")))
}

/// The `components` compound inside an item's SNBT.
fn components_of(item: &str) -> Option<&str> {
    let at = ["components:", "\"components\":"].iter().find_map(|k| Some(item.find(k)? + k.len()))?;
    let rest = item[at..].trim_start();
    let (mut depth, mut quote, mut escaped) = (0, None, false);
    for (i, c) in rest.char_indices() {
        match (quote, c) {
            (Some(_), _) if escaped => escaped = false,
            (Some(_), '\\') => escaped = true,
            (Some(q), _) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{') => depth += 1,
            (None, '}') => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn panel_stack(host: &dyn ClientHost, stack: &ItemStack) -> Stack {
    let components = stack
        .components()
        .and_then(|_| host.item_to_snbt(stack))
        .and_then(|s| components_of(&s).and_then(component_list))
        .unwrap_or_default();
    Stack { item: stack.item(), count: stack.count(), components }
}

/// The creative search tab's stacks, or each item once while the game hasn't built that tab
/// (it may not have in survival).
fn every_item(host: &dyn ClientHost) -> Vec<ItemStack> {
    let stacks = host.creative_search_items();
    if !stacks.is_empty() {
        return stacks;
    }
    host.item_ids()
        .iter()
        .filter(|id| id.to_string() != "minecraft:air")
        .filter_map(|id| ItemStack::new(host.item_key(id)?, 1))
        .collect()
}

fn plain(host: &dyn ClientHost, id: &str) -> Option<Stack> {
    let item = host.item_key(&Identifier::parse(id).ok()?)?;
    Some(Stack { item, count: 1, components: String::new() })
}

fn choices(host: &dyn ClientHost, ingredient: &Ingredient) -> Vec<Stack> {
    ingredient.order.iter().filter_map(|id| plain(host, id)).collect()
}

/// A shaped recipe's grid: its size and which cells hold something, row by row.
pub fn pattern(rows: &[&str]) -> Option<((u32, u32), Vec<bool>)> {
    let width = rows.iter().map(|r| r.chars().count()).max()?;
    let cells = rows
        .iter()
        .flat_map(|r| {
            let filled: Vec<bool> = r.chars().map(|c| c != ' ').collect();
            (0..width).map(move |i| filled.get(i).copied().unwrap_or(false))
        })
        .collect();
    let size = (width as u32, rows.len() as u32);
    ((1..=3).contains(&size.0) && (1..=3).contains(&size.1)).then_some((size, cells))
}

fn entry(host: &dyn ClientHost, station: usize, recipe: &Recipe) -> Option<Entry> {
    let mut note = String::new();
    let mut size = (1, 1);
    let (layout, slots, result) = if let Some(rule) = &recipe.rule {
        match rule {
            RecipeRule::Stonecutting { input, result } => (
                RecipeLayout::Single,
                vec![choices(host, input)],
                panel_stack(host, result),
            ),
            RecipeRule::SmithingTransform { template, base, addition, result } => {
                let slot = |i: &Option<Ingredient>| {
                    i.as_ref().map(|i| choices(host, i)).unwrap_or_default()
                };
                (
                    RecipeLayout::Smithing,
                    vec![slot(template), choices(host, base), slot(addition)],
                    plain(host, result.item.as_deref()?)?,
                )
            }
            RecipeRule::SmithingTrim { template, base, addition, .. } => {
                let base = choices(host, base);
                let result = base.first()?.clone();
                (
                    RecipeLayout::Smithing,
                    vec![choices(host, template), base, choices(host, addition)],
                    result,
                )
            }
            _ => return None,
        }
    } else {
        let result = panel_stack(host, recipe.results.first()?);
        let mut filled = recipe.ingredients.iter().map(|i| choices(host, i));
        if let Some(ticks) = recipe.cooking_time {
            let seconds = format!("{}", f64::from(ticks) / 20.0);
            let experience = format!("{}", recipe.experience.unwrap_or(0.0));
            note = settings::text_with(host, "pocketkit.recipes.cooking", &[&seconds, &experience]);
            (RecipeLayout::Cooking, vec![filled.next()?], result)
        } else {
            let rows: Option<Vec<&str>> = recipe
                .json
                .get("pattern")
                .and_then(|p| p.as_array())
                .map(|rows| rows.iter().filter_map(|r| r.as_str()).collect());
            let slots = if let Some((shape, cells)) = rows.as_deref().and_then(pattern) {
                size = shape;
                cells
                    .into_iter()
                    .map(|full| if full { filled.next().unwrap_or_default() } else { Vec::new() })
                    .collect()
            } else {
                let slots: Vec<_> = filled.collect();
                let width = if slots.len() > 4 { 3 } else { (slots.len() as u32).clamp(1, 2) };
                size = (width, (slots.len() as u32).div_ceil(width).max(1));
                note = settings::text(host, "pocketkit.recipes.shapeless");
                slots
            };
            (RecipeLayout::Grid, slots, result)
        }
    };
    Some(Entry { id: recipe.id.clone(), station, layout, size, slots, result, note })
}

impl Viewer {
    /// The recipes or the language changed: read them again when next needed.
    pub fn refresh(&mut self) {
        self.ready = false;
    }

    pub fn hide(&mut self, host: &mut dyn ClientHost) {
        if self.ready {
            host.panel_recipes(ID, "", Vec::new(), 0, Vec::new());
            host.panel_items(ID, Vec::new());
            *self = Self::default();
        }
    }

    /// Reads the items and recipes once, when a container screen first opens.
    pub fn tick(&mut self, host: &mut dyn ClientHost) {
        if !settings::on(host, RECIPES) {
            self.hide(host);
            return;
        }
        if host.screen_menu().is_none() {
            self.place = None;
            return;
        }
        let language = host.client_session().client_language().unwrap_or_default();
        if self.ready && language == self.language {
            return;
        }
        self.language = language;
        self.items = every_item(host)
            .iter()
            .map(|stack| Item {
                stack: panel_stack(host, stack),
                name: host.hover_name(stack).to_lowercase(),
                id: stack.item().id(host),
            })
            .collect();
        self.entries.clear();
        let types = host.recipe_types();
        for (station, (kind, _)) in STATIONS.iter().enumerate() {
            for name in types.iter().filter(|t| t.as_str() == *kind) {
                let recipes = host.recipes_of_type(name);
                self.entries.extend(recipes.iter().filter_map(|r| entry(host, station, r)));
            }
        }
        self.ready = true;
        self.history.clear();
        host.panel_style(ID, PanelStyle::Classic { centred_search: false, window_width: 0 });
        self.search(host);
    }

    fn search(&mut self, host: &mut dyn ClientHost) {
        self.found = (0..self.items.len())
            .filter(|&i| matches(&self.query, &self.items[i].name, &self.items[i].id))
            .collect();
        self.offset = 0;
        self.list(host);
    }

    fn list(&self, host: &mut dyn ClientHost) {
        let items = self.found[self.offset.min(self.found.len())..]
            .iter()
            .map(|&i| self.items[i].stack.clone())
            .collect();
        host.panel_items(ID, items);
    }

    /// The wheel over the item list moves it row by row. True when it was over the list.
    pub fn wheel(&mut self, host: &mut dyn ClientHost, by: f64) -> bool {
        let Some(place) = self.place.filter(|_| self.ready) else {
            return false;
        };
        let row = columns(place);
        let [x, y] = host.cursor();
        let left = place.window[0] + place.window[2] + 2.0;
        if row == 0 || x < left || !(22.0..place.screen[1] - 24.0).contains(&y) {
            return false;
        }
        if self.history.is_empty() && by != 0.0 {
            let last = self.found.len().saturating_sub(1) / row * row;
            self.offset = if by < 0.0 {
                (self.offset + row).min(last)
            } else {
                self.offset.saturating_sub(row)
            };
            self.list(host);
        }
        true
    }

    pub fn event(&mut self, host: &mut dyn ClientHost, event: &PanelEvent) {
        match event {
            PanelEvent::Search(text) => {
                self.query.clone_from(text);
                self.close(host);
                self.search(host);
            }
            PanelEvent::Clicked { index, right } => {
                let item = self.found.get(self.offset + *index as usize);
                if let Some(item) = item.map(|&i| self.items[i].stack.item) {
                    self.open(host, item, *right);
                }
            }
            PanelEvent::Key { key, stack } => {
                for (id, uses) in [(KEY_RECIPES, false), (KEY_USES, true)] {
                    if host.mod_key(ID, id).is_some_and(|(bound, _)| bound == *key) {
                        self.open(host, stack.item, uses);
                        return;
                    }
                }
            }
            PanelEvent::SlotClicked { stack: Some(stack), right, .. } => {
                self.open(host, stack.item, *right);
            }
            PanelEvent::Action(index) => {
                if let Some(&entry) = self.shown.get(*index as usize) {
                    let all = host.modifiers().bits & 1 != 0;
                    host.transfer_recipe_id(&self.entries[entry].id, all);
                }
            }
            PanelEvent::Tab(index) => {
                if let Some(page) = self.history.last().cloned()
                    && let Some(&station) = self.stations(&page).get(*index as usize)
                {
                    self.history.last_mut().expect("a page is open").station = station;
                    self.show(host);
                }
            }
            PanelEvent::Back => {
                self.history.pop();
                if self.history.is_empty() { self.close(host) } else { self.show(host) }
            }
            _ => {}
        }
    }

    fn close(&mut self, host: &mut dyn ClientHost) {
        self.history.clear();
        self.shown.clear();
        host.panel_recipes(ID, "", Vec::new(), 0, Vec::new());
    }

    /// The recipes a page is about, whatever their station.
    fn about(&self, page: &Page) -> impl Iterator<Item = (usize, &Entry)> {
        let (item, uses) = (page.item, page.uses);
        self.entries.iter().enumerate().filter(move |(_, e)| {
            if uses {
                e.slots.iter().flatten().any(|s| s.item == item)
            } else {
                e.result.item == item
            }
        })
    }

    fn stations(&self, page: &Page) -> Vec<usize> {
        let mut stations: Vec<usize> = self.about(page).map(|(_, e)| e.station).collect();
        stations.sort_unstable();
        stations.dedup();
        stations
    }

    fn open(&mut self, host: &mut dyn ClientHost, item: ItemKey, uses: bool) {
        let mut page = Page { item, uses, station: 0 };
        let Some(&station) = self.stations(&page).first() else {
            let key = if uses { "no_uses" } else { "no_recipes" };
            let line = Text::translate(format!("pocketkit.recipes.{key}"), Vec::new());
            let _ = host.show_action_bar(line);
            return;
        };
        page.station = station;
        self.history.push(page);
        self.show(host);
    }

    fn show(&mut self, host: &mut dyn ClientHost) {
        let Some(page) = self.history.last().cloned() else { return };
        let stations = self.stations(&page);
        let tabs = stations.iter().filter_map(|&s| plain(host, STATIONS[s].1)).collect();
        let tab = stations.iter().position(|&s| s == page.station).unwrap_or(0) as u32;
        let shown: Vec<usize> = self
            .about(&page)
            .filter(|(_, e)| e.station == page.station)
            .map(|(i, _)| i)
            .take(MOST_RECIPES)
            .collect();
        let views = shown.iter().map(|&i| view(&self.entries[i], page.item)).collect();
        let name = ItemStack::new(page.item, 1).map(|s| host.hover_name(&s)).unwrap_or_default();
        let key = if page.uses { "pocketkit.recipes.uses" } else { "pocketkit.recipes.making" };
        let title = settings::text_with(host, key, &[&name]);
        self.shown = shown;
        host.panel_recipes(ID, &title, tabs, tab, views);
    }
}

fn view(entry: &Entry, item: ItemKey) -> RecipeView {
    let slots = entry
        .slots
        .iter()
        .map(|slot| {
            // The item asked about first, so it shows at once among a tag's many.
            let mut slot = slot.clone();
            slot.sort_by_key(|s| s.item != item);
            slot.truncate(MOST_STACKS);
            slot
        })
        .collect();
    let results = vec![RecipeResult::new(vec![entry.result.clone()])];
    let mut view = RecipeView::new(entry.layout, slots, results);
    (view.width, view.height) = entry.size;
    view.note.clone_from(&entry.note);
    view.action = (entry.station == 0).then_some(true);
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_match_names_ids_and_mods() {
        assert!(matches("", "stone", "minecraft:stone"));
        assert!(matches("Épée fer", "épée en fer", "minecraft:iron_sword"));
        assert!(matches("iron", "épée en fer", "minecraft:iron_sword"));
        assert!(matches("@mine sword", "iron sword", "minecraft:iron_sword"));
        assert!(!matches("@other sword", "iron sword", "minecraft:iron_sword"));
    }

    #[test]
    fn patterns_keep_their_holes() {
        let (size, cells) = pattern(&["##", " #"]).unwrap();
        assert_eq!((size, cells), ((2, 2), vec![true, true, false, true]));
        assert_eq!(pattern(&["####"]), None);
    }

    #[test]
    fn item_components_become_the_panels_list() {
        let item = r#"{id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"a,}b"},"x:y":[1,2]}}"#;
        let list = component_list(components_of(item).unwrap()).unwrap();
        assert_eq!(list, r#"[minecraft:potion_contents={potion:"a,}b"},x:y=[1,2]]"#);
        assert_eq!(component_list("{}"), None);
    }

    #[test]
    fn columns_follow_the_games_layout() {
        let place = |w: f32| Place { window: [(w - 176.0) / 2.0, 37.0, 176.0, 166.0], screen: [w, 240.0] };
        assert_eq!(columns(place(427.0)), 6);
        assert_eq!(columns(place(900.0)), 12);
        assert_eq!(columns(place(200.0)), 0);
    }
}
