//! The recipe viewer: every item beside any inventory with a search box, and a window with how to
//! make each one, what it is used in, and "+" to fill the crafting grid. The mod draws and
//! handles all of it itself, so it works the same in the creative inventory.
use crate::settings::{self, ID, KEY_RECIPES, KEY_USES, RECIPES};
use mod_api::*;

/// Recipe types in tab order, each with the block that makes it.
const STATIONS: [(&str, &str); 7] = [
    ("minecraft:crafting", "minecraft:crafting_table"),
    ("minecraft:smelting", "minecraft:furnace"),
    ("minecraft:blasting", "minecraft:blast_furnace"),
    ("minecraft:smoking", "minecraft:smoker"),
    ("minecraft:campfire_cooking", "minecraft:campfire"),
    ("minecraft:stonecutting", "minecraft:stonecutter"),
    ("minecraft:smithing", "minecraft:smithing_table"),
];

const SLOT: f32 = 18.0;
/// The recipe window's width, the height above its recipes, and one recipe's height.
const WIDTH: f32 = 196.0;
const HEAD: f32 = 46.0;
const ROW: f32 = 64.0;
const SEARCH_MAX: usize = 50;
/// Ticks without a drawn inventory before the viewer counts it as closed.
const GONE: u32 = 5;

const WHITE: u32 = 0xFFFF_FFFF;
const GREY: u32 = 0xFFA0_A0A0;
const PANEL: u32 = 0xFF2B_2B33;
const EDGE: u32 = 0xFF6A_6A78;
const WELL: u32 = 0xFF16_161C;
const LIT: u32 = 0x60FF_FFFF;

type Rect = [f32; 4];

fn inside([x, y]: [f32; 2], r: Rect) -> bool {
    x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
}

struct Item {
    stack: ItemStack,
    /// Folded name and id, for the search.
    name: String,
    id: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Grid,
    Row,
}

struct Entry {
    id: String,
    station: usize,
    shape: Shape,
    width: usize,
    slots: Vec<Vec<ItemStack>>,
    result: ItemStack,
    note: String,
}

#[derive(Clone)]
struct Page {
    stack: ItemStack,
    uses: bool,
    station: usize,
    /// The first recipe shown, in pages.
    page: usize,
}

/// Where the item list's parts are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct List {
    x: f32,
    y: f32,
    columns: usize,
    rows: usize,
    search: Rect,
}

impl List {
    /// The list right of `window`, or none without room for it.
    pub fn new(window: Rect, screen: [f32; 2]) -> Option<Self> {
        let left = window[0] + window[2] + 4.0;
        let columns = (((screen[0] - 6.0 - left) / SLOT).floor().max(0.0) as usize).min(9);
        let rows = ((screen[1] - 28.0) / SLOT).floor().max(0.0) as usize;
        let x = screen[0] - 6.0 - columns as f32 * SLOT;
        let search = [x, screen[1] - 20.0, columns as f32 * SLOT, 16.0];
        (columns > 0 && rows > 0).then_some(Self { x, y: 4.0, columns, rows, search })
    }

    fn area(&self) -> Rect {
        // The scroll bar is 4 wide, right of the items.
        [self.x, self.y, self.columns as f32 * SLOT + 6.0, self.rows as f32 * SLOT]
    }

    fn slot(&self, n: usize) -> Rect {
        let (column, row) = (n % self.columns, n / self.columns);
        [self.x + column as f32 * SLOT, self.y + row as f32 * SLOT, SLOT, SLOT]
    }

    fn at(&self, mouse: [f32; 2]) -> Option<usize> {
        (0..self.columns * self.rows).find(|&n| inside(mouse, self.slot(n)))
    }

    /// The furthest the list scrolls, in rows.
    fn last_row(&self, items: usize) -> usize {
        items.div_ceil(self.columns).saturating_sub(self.rows)
    }
}

/// The recipe window: its rectangle and how many recipes it shows at once.
pub fn window(screen: [f32; 2]) -> (Rect, usize) {
    let each = (((screen[1] - 16.0 - HEAD) / ROW).floor().max(1.0) as usize).min(3);
    let height = HEAD + each as f32 * ROW + 4.0;
    let at = |room: f32, size: f32| ((room - size) / 2.0).floor().max(0.0);
    ([at(screen[0], WIDTH), at(screen[1], height), WIDTH, height], each)
}

/// The window's buttons.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Button {
    Back,
    Close,
    Previous,
    Next,
}

fn button([x, y, w, _]: Rect, button: Button) -> Rect {
    match button {
        Button::Back => [x + 5.0, y + 5.0, 14.0, 14.0],
        Button::Close => [x + w - 19.0, y + 5.0, 14.0, 14.0],
        Button::Previous => [x + w - 58.0, y + 25.0, 12.0, 14.0],
        Button::Next => [x + w - 17.0, y + 25.0, 12.0, 14.0],
    }
}

const BUTTONS: [(Button, &str); 4] = [
    (Button::Back, "<"),
    (Button::Close, "x"),
    (Button::Previous, "<"),
    (Button::Next, ">"),
];

fn tab([x, y, ..]: Rect, n: usize) -> Rect {
    [x + 5.0 + n as f32 * SLOT, y + 23.0, SLOT, SLOT]
}

/// Where recipe `n` on the page starts.
fn row([x, y, w, _]: Rect, n: usize) -> Rect {
    [x + 5.0, y + HEAD + n as f32 * ROW, w - 10.0, ROW - 3.0]
}

/// Ingredient `n` of a recipe drawn in `row`: a grid from the top, or one row in the middle.
fn ingredient(row: Rect, shape: Shape, width: usize, n: usize) -> Rect {
    let (column, line) = (n % width.max(1), n / width.max(1));
    let top = if shape == Shape::Grid { 3.0 } else { 21.0 };
    [row[0] + 4.0 + column as f32 * SLOT, row[1] + top + line as f32 * SLOT, SLOT, SLOT]
}

fn result(row: Rect) -> Rect {
    [row[0] + 88.0, row[1] + 21.0, SLOT, SLOT]
}

fn plus(row: Rect) -> Rect {
    [row[0] + 152.0, row[1] + 23.0, 14.0, 14.0]
}

/// What a click or key asked for that only the tick can do.
enum Ask {
    Open(ItemStack, bool),
    Fill(String, bool),
}

#[derive(Default)]
pub struct Viewer {
    items: Vec<Item>,
    entries: Vec<Entry>,
    query: String,
    typing: bool,
    /// Indices into `items` the search lets through, and how many rows the wheel scrolled past.
    found: Vec<usize>,
    first_row: usize,
    history: Vec<Page>,
    language: String,
    ready: bool,
    /// The open inventory's window and the screen's size, while one is drawn.
    place: Option<(Rect, [f32; 2])>,
    unseen: u32,
    ticks: usize,
    asks: Vec<Ask>,
    /// A short line over the search box ("No recipe"), and the tick it goes.
    message: Option<(String, usize)>,
    /// A mouse button whose press the viewer took: its drag and release are too.
    pressed: Option<i32>,
}

/// Lower case and without accents, so `Epee` finds `épée`.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'î' | 'ï' | 'í' => out.push('i'),
            'ô' | 'ö' | 'ó' | 'õ' => out.push('o'),
            'û' | 'ü' | 'ù' | 'ú' => out.push('u'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            '’' => out.push('\''),
            c => out.push(c),
        }
    }
    out
}

/// Whether an item answers a search: every word in its name or id, `@word` in its mod's.
/// The id's mod only counts for a word with a colon: every vanilla id has "craft" in it.
pub fn matches(query: &str, name: &str, id: &str) -> bool {
    let (space, path) = id.split_once(':').unwrap_or(("minecraft", id));
    fold(query).split_whitespace().all(|word| match word.strip_prefix('@') {
        Some(wanted) => space.contains(wanted),
        None if word.contains(':') => id.contains(word),
        None => name.contains(word) || path.contains(word),
    })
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

fn plain(host: &dyn ClientHost, id: &str) -> Option<ItemStack> {
    ItemStack::new(host.item_key(&Identifier::parse(id).ok()?)?, 1)
}

fn choices(host: &dyn ClientHost, ingredient: &Ingredient) -> Vec<ItemStack> {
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
    let mut size = (3, 1);
    let (shape, slots, result) = if let Some(rule) = &recipe.rule {
        match rule {
            RecipeRule::Stonecutting { input, result } => (
                Shape::Row,
                vec![choices(host, input)],
                result.clone(),
            ),
            RecipeRule::SmithingTransform { template, base, addition, result } => {
                let slot = |i: &Option<Ingredient>| {
                    i.as_ref().map(|i| choices(host, i)).unwrap_or_default()
                };
                (
                    Shape::Row,
                    vec![slot(template), choices(host, base), slot(addition)],
                    plain(host, result.item.as_deref()?)?,
                )
            }
            RecipeRule::SmithingTrim { template, base, addition, .. } => {
                let base = choices(host, base);
                let result = base.first()?.clone();
                (
                    Shape::Row,
                    vec![choices(host, template), base, choices(host, addition)],
                    result,
                )
            }
            _ => return None,
        }
    } else {
        let result = recipe.results.first()?.clone();
        let mut filled = recipe.ingredients.iter().map(|i| choices(host, i));
        if let Some(ticks) = recipe.cooking_time {
            let seconds = format!("{}", f64::from(ticks) / 20.0);
            let experience = format!("{}", recipe.experience.unwrap_or(0.0));
            note = settings::text_with(host, "pocketkit.recipes.cooking", &[&seconds, &experience]);
            (Shape::Row, vec![filled.next()?], result)
        } else {
            let rows: Option<Vec<&str>> = recipe
                .json
                .get("pattern")
                .and_then(|p| p.as_array())
                .map(|rows| rows.iter().filter_map(|r| r.as_str()).collect());
            let slots = if let Some((grid, cells)) = rows.as_deref().and_then(pattern) {
                size = grid;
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
            (Shape::Grid, slots, result)
        }
    };
    Some(Entry { id: recipe.id.clone(), station, shape, width: size.0 as usize, slots, result, note })
}

fn frame(draw: &mut dyn DrawContext, [x, y, w, h]: Rect, inner: u32) {
    draw.fill([x, y, w, h], EDGE);
    draw.fill([x + 1.0, y + 1.0, w - 2.0, h - 2.0], inner);
}

fn draw_button(draw: &mut dyn DrawContext, r: Rect, label: &str, mouse: [f32; 2], on: bool) {
    frame(draw, r, if on && inside(mouse, r) { EDGE } else { WELL });
    let x = r[0] + ((r[2] - draw.text_width(label)) / 2.0).round();
    draw.text(label, [x, r[1] + 3.0], if on { WHITE } else { 0xFF60_6060 }, false);
}

/// `text` cut with "..." to fit `width`.
fn fit(draw: &dyn DrawContext, text: &str, width: f32) -> String {
    if draw.text_width(text) <= width {
        return text.to_owned();
    }
    let mut cut: Vec<char> = text.chars().collect();
    while cut.pop().is_some() {
        let short: String = cut.iter().collect::<String>() + "...";
        if draw.text_width(&short) <= width {
            return short;
        }
    }
    String::new()
}

fn draw_stack(draw: &mut dyn DrawContext, stack: &ItemStack, slot: Rect) {
    let count = (stack.count() > 1).then(|| stack.count().to_string());
    draw.gui_draw_item_with(stack, [slot[0] + 1.0, slot[1] + 1.0], count.as_deref());
}

/// Whether the viewer sits beside this screen.
pub fn is_inventory(screen: &ScreenView<'_>) -> bool {
    matches!(screen.id, "inventory" | "creative")
}

impl Viewer {
    /// The recipes or the language changed: read them again when next needed.
    pub fn refresh(&mut self) {
        self.ready = false;
    }

    /// Whether the recipe window covers the inventory.
    pub fn is_open(&self) -> bool {
        self.showing() && !self.history.is_empty()
    }

    fn showing(&self) -> bool {
        self.ready && self.place.is_some()
    }

    fn list(&self) -> Option<List> {
        self.place.filter(|_| self.ready).and_then(|(window, screen)| List::new(window, screen))
    }

    /// Reads the items and recipes when an inventory first opens, and does what clicks asked.
    /// A recipe to put in the crafting grid is returned for the caller to send.
    pub fn tick(&mut self, host: &dyn ClientHost) -> Option<(String, bool)> {
        self.ticks += 1;
        self.unseen += 1;
        if !settings::on(host, RECIPES) {
            *self = Self::default();
            return None;
        }
        if self.unseen > GONE {
            self.place = None;
            self.typing = false;
            self.pressed = None;
            self.history.clear();
            self.asks.clear();
        }
        self.place?;
        let language = host.client_session().client_language().unwrap_or_default();
        if !self.ready || language != self.language {
            self.language = language;
            self.read(host);
        }
        let mut fill = None;
        for ask in std::mem::take(&mut self.asks) {
            match ask {
                Ask::Open(stack, uses) => self.open(host, stack, uses),
                Ask::Fill(recipe, all) => {
                    self.history.clear();
                    fill = Some((recipe, all));
                }
            }
        }
        fill
    }

    fn read(&mut self, host: &dyn ClientHost) {
        self.items = every_item(host)
            .into_iter()
            .map(|stack| Item {
                name: fold(&host.hover_name(&stack)),
                id: stack.item().id(host),
                stack,
            })
            .collect();
        self.entries.clear();
        for (station, (kind, _)) in STATIONS.iter().enumerate() {
            let recipes = host.recipes_of_type(kind);
            self.entries.extend(recipes.iter().filter_map(|r| entry(host, station, r)));
        }
        self.history.clear();
        self.ready = true;
        self.search();
    }

    fn search(&mut self) {
        self.found = (0..self.items.len())
            .filter(|&i| matches(&self.query, &self.items[i].name, &self.items[i].id))
            .collect();
        self.first_row = 0;
    }

    /// The recipes a page is about, whatever their station.
    fn about(&self, page: &Page) -> impl Iterator<Item = &Entry> {
        let (item, uses) = (page.stack.item(), page.uses);
        self.entries.iter().filter(move |e| {
            if uses {
                e.slots.iter().flatten().any(|s| s.item() == item)
            } else {
                e.result.item() == item
            }
        })
    }

    fn stations(&self, page: &Page) -> Vec<usize> {
        let mut stations: Vec<usize> = self.about(page).map(|e| e.station).collect();
        stations.sort_unstable();
        stations.dedup();
        stations
    }

    fn shown(&self, page: &Page) -> Vec<&Entry> {
        self.about(page).filter(|e| e.station == page.station).collect()
    }

    fn open(&mut self, host: &dyn ClientHost, stack: ItemStack, uses: bool) {
        let mut page = Page { stack, uses, station: 0, page: 0 };
        let Some(&station) = self.stations(&page).first() else {
            let key = if uses { "no_uses" } else { "no_recipes" };
            let line = settings::text(host, &format!("pocketkit.recipes.{key}"));
            self.message = Some((line, self.ticks + 50));
            return;
        };
        page.station = station;
        self.typing = false;
        self.history.push(page);
    }

    /// The stack a slot shows now: the one asked about, else each choice in turn.
    fn choice<'a>(&self, choices: &'a [ItemStack], page: &Page) -> Option<&'a ItemStack> {
        choices
            .iter()
            .find(|s| page.uses && s.item() == page.stack.item())
            .or_else(|| choices.get(self.ticks / 20 % choices.len().max(1)))
    }

    /// Each recipe on the open page with the row it is drawn in.
    fn rows(&self) -> Vec<(Rect, &Entry)> {
        let (Some(page), Some((_, screen))) = (self.history.last(), self.place) else {
            return Vec::new();
        };
        let (window, each) = window(screen);
        let shown = self.shown(page).into_iter().skip(page.page * each).take(each);
        shown.enumerate().map(|(n, e)| (row(window, n), e)).collect()
    }

    fn pages(&self) -> usize {
        let (Some(page), Some((_, screen))) = (self.history.last(), self.place) else { return 1 };
        self.shown(page).len().div_ceil(window(screen).1).max(1)
    }

    fn turn(&mut self, forward: bool) {
        let pages = self.pages();
        if let Some(page) = self.history.last_mut() {
            page.page = (page.page + if forward { 1 } else { pages - 1 }) % pages;
        }
    }

    /// The viewer's own stack under the pointer: in the recipe window, else in the list.
    fn pointed(&self, mouse: [f32; 2]) -> Option<ItemStack> {
        if self.is_open() {
            let page = self.history.last()?;
            for (row, entry) in self.rows() {
                if inside(mouse, result(row)) {
                    return Some(entry.result.clone());
                }
                for (n, choices) in entry.slots.iter().enumerate() {
                    if inside(mouse, ingredient(row, entry.shape, entry.width, n)) {
                        return self.choice(choices, page).cloned();
                    }
                }
            }
            if inside(mouse, window(self.place?.1).0) {
                return None;
            }
        }
        let list = self.list()?;
        let n = self.first_row * list.columns + list.at(mouse)?;
        self.found.get(n).map(|&i| self.items[i].stack.clone())
    }

    /// The game's own stack under the pointer.
    fn slot_pointed(&self, host: &dyn ClientHost, mouse: [f32; 2]) -> Option<ItemStack> {
        if self.is_open() {
            return None;
        }
        let menu = host.screen_menu()?;
        let slot = menu.hovered_slot(host).and_then(|slot| menu.slot(host, slot).flatten());
        slot.or_else(|| {
            let cells = menu.creative_catalog(host)?;
            cells.into_iter().find(|(cell, _)| inside(mouse, *cell))?.1
        })
    }

    /// A mouse press. True when it was the viewer's.
    pub fn press(&mut self, mouse: [f32; 2], button_id: i32, shift: bool) -> bool {
        self.pressed = None;
        if !self.showing() {
            return false;
        }
        let Some((_, screen)) = self.place else { return false };
        let taken = self.click(mouse, screen, button_id, shift);
        self.pressed = taken.then_some(button_id);
        taken
    }

    fn click(&mut self, mouse: [f32; 2], screen: [f32; 2], button_id: i32, shift: bool) -> bool {
        let list = self.list();
        self.typing = list.is_some_and(|l| inside(mouse, l.search));
        if self.typing {
            if button_id == 1 {
                self.query.clear();
                self.search();
            }
            return true;
        }
        let uses = button_id == 1;
        if let Some(stack) = self.pointed(mouse) {
            if matches!(button_id, 0 | 1) {
                self.asks.push(Ask::Open(stack, uses));
            }
            return true;
        }
        if list.is_some_and(|l| inside(mouse, l.area())) {
            return true;
        }
        if !self.is_open() {
            return false;
        }
        let (window, _) = window(screen);
        if !inside(mouse, window) {
            self.history.clear();
            return true;
        }
        if button_id != 0 {
            return true;
        }
        for (which, _) in BUTTONS {
            if inside(mouse, button(window, which)) {
                match which {
                    Button::Back => drop(self.history.pop()),
                    Button::Close => self.history.clear(),
                    Button::Previous => self.turn(false),
                    Button::Next => self.turn(true),
                }
                return true;
            }
        }
        let stations = self.history.last().map(|p| self.stations(p)).unwrap_or_default();
        if let Some(n) = (0..stations.len()).find(|&n| inside(mouse, tab(window, n))) {
            if let Some(page) = self.history.last_mut() {
                (page.station, page.page) = (stations[n], 0);
            }
            return true;
        }
        let fill = self
            .rows()
            .into_iter()
            .find(|(row, e)| e.station == 0 && inside(mouse, plus(*row)))
            .map(|(_, e)| e.id.clone());
        if let Some(recipe) = fill {
            self.asks.push(Ask::Fill(recipe, shift));
        }
        true
    }

    /// Whether a drag or release belongs to a press the viewer took.
    pub fn held(&mut self, button_id: i32, release: bool) -> bool {
        let ours = self.pressed == Some(button_id);
        if ours && release {
            self.pressed = None;
        }
        ours
    }

    /// The wheel: turns the recipe pages, or scrolls the list. True when it was the viewer's.
    pub fn wheel(&mut self, mouse: [f32; 2], by: f64) -> bool {
        let over = self.list().filter(|l| inside(mouse, l.area()));
        if let Some(list) = over {
            let last = list.last_row(self.found.len());
            if by < 0.0 {
                self.first_row = (self.first_row + 1).min(last);
            } else if by > 0.0 {
                self.first_row = self.first_row.min(last).saturating_sub(1);
            }
            return true;
        }
        if self.is_open() && by != 0.0 {
            self.turn(by < 0.0);
        }
        self.is_open()
    }

    /// A key press. True when it was the viewer's.
    pub fn key(&mut self, host: &dyn ClientHost, key: &str, repeat: bool, mouse: [f32; 2]) -> bool {
        if !self.showing() {
            return false;
        }
        if self.typing {
            match key {
                "key.keyboard.backspace" => {
                    self.query.pop();
                    self.search();
                }
                "key.keyboard.delete" => {
                    self.query.clear();
                    self.search();
                }
                "key.keyboard.escape" | "key.keyboard.enter" | "key.keyboard.keypad.enter" => {
                    self.typing = false;
                }
                _ => {}
            }
            return true;
        }
        if self.is_open() && !repeat {
            match key {
                "key.keyboard.escape" => {
                    self.history.clear();
                    return true;
                }
                "key.keyboard.backspace" => {
                    self.history.pop();
                    return true;
                }
                "key.keyboard.left" | "key.keyboard.right" => {
                    self.turn(key.ends_with("right"));
                    return true;
                }
                _ => {}
            }
        }
        for (id, uses) in [(KEY_RECIPES, false), (KEY_USES, true)] {
            if !repeat
                && host.mod_key(ID, id).is_some_and(|(bound, _)| bound == key)
                && let Some(stack) = self.pointed(mouse).or_else(|| self.slot_pointed(host, mouse))
            {
                self.asks.push(Ask::Open(stack, uses));
            }
        }
        // Not taken: the same key may be typing in the screen's own box (see `typed`).
        false
    }

    /// A typed character. `elsewhere` when one of the game's own text boxes has the keys: then
    /// an R or U over an item was only a letter. True when it went into the search box.
    pub fn typed(&mut self, c: char, elsewhere: bool) -> bool {
        if self.typing && self.showing() {
            if self.query.chars().count() < SEARCH_MAX && !c.is_control() {
                self.query.push(c);
                self.search();
            }
            return true;
        }
        if elsewhere {
            self.asks.retain(|ask| !matches!(ask, Ask::Open(..)));
        }
        false
    }

    /// Draws the item list beside the inventory, under the game's tooltips.
    pub fn draw_list(&mut self, host: &dyn ClientHost, event: &mut ScreenRenderForegroundEvent<'_>) {
        if !settings::on(host, RECIPES) {
            return;
        }
        self.place = Some((event.screen.rect, event.draw.size()));
        self.unseen = 0;
        let Some(list) = self.list() else { return };
        let (draw, mouse) = (&mut *event.draw, event.screen.mouse);
        let last = list.last_row(self.found.len());
        self.first_row = self.first_row.min(last);
        for (n, &i) in self.found[(self.first_row * list.columns).min(self.found.len())..]
            .iter()
            .take(list.columns * list.rows)
            .enumerate()
        {
            let slot = list.slot(n);
            if inside(mouse, slot) {
                draw.fill(slot, LIT);
            }
            draw.gui_draw_item_with(&self.items[i].stack, [slot[0] + 1.0, slot[1] + 1.0], None);
        }
        if last > 0 {
            let [x, y, w, h] = list.area();
            let bar = (h * list.rows as f32 / (last + list.rows) as f32).max(8.0);
            let at = y + (h - bar) * self.first_row as f32 / last as f32;
            draw.fill([x + w - 4.0, y, 3.0, h], WELL);
            draw.fill([x + w - 4.0, at, 3.0, bar], GREY);
        }
        let [x, y, w, h] = list.search;
        draw.fill([x, y, w, h], if self.typing { WHITE } else { EDGE });
        draw.fill([x + 1.0, y + 1.0, w - 2.0, h - 2.0], 0xFF00_0000);
        let at = [x + 4.0, y + 4.0];
        if self.query.is_empty() && !self.typing {
            let hint = fit(draw, &settings::text(host, "pocketkit.recipes.search"), w - 8.0);
            draw.text(&hint, at, GREY, false);
        } else {
            // The end of a long search stays in view.
            let caret = if self.typing && self.ticks / 10 % 2 == 0 { "_" } else { "" };
            let mut text = self.query.clone();
            while !text.is_empty() && draw.text_width(&text) > w - 14.0 {
                text.remove(0);
            }
            let color = if self.found.is_empty() { 0xFFFF_5555 } else { WHITE };
            draw.text(&format!("{text}{caret}"), at, color, false);
        }
        if let Some((line, until)) = &self.message
            && *until > self.ticks
        {
            let width = draw.text_width(line) + 8.0;
            let left = (x + w - width).max(0.0);
            draw.fill([left, y - 14.0, width, 13.0], 0xE000_0000);
            draw.text(line, [left + 4.0, y - 11.0], WHITE, false);
        }
    }

    /// Draws the recipe window over everything, and the tooltip of the viewer's own items.
    pub fn draw_window(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if !self.showing() || !settings::on(host, RECIPES) {
            return;
        }
        let (draw, mouse) = (&mut *event.draw, event.screen.mouse);
        if let (Some(page), Some((_, screen))) = (self.history.last(), self.place) {
            let (window, _) = window(screen);
            frame(draw, window, PANEL);
            let pages = self.pages();
            for (which, label) in BUTTONS {
                let on = pages > 1 || matches!(which, Button::Back | Button::Close);
                draw_button(draw, button(window, which), label, mouse, on);
            }
            let key = if page.uses { "uses" } else { "making" };
            let name = host.hover_name(&page.stack);
            let title = settings::text_with(host, &format!("pocketkit.recipes.{key}"), &[&name]);
            let title = fit(draw, &title, WIDTH - 46.0);
            let x = window[0] + ((WIDTH - draw.text_width(&title)) / 2.0).round();
            draw.text(&title, [x, window[1] + 8.0], WHITE, false);
            for (n, &station) in self.stations(page).iter().enumerate() {
                let slot = tab(window, n);
                frame(draw, slot, if station == page.station { EDGE } else { WELL });
                if let Some(stack) = plain(host, STATIONS[station].1) {
                    draw_stack(draw, &stack, slot);
                }
            }
            let count = format!("{}/{pages}", page.page + 1);
            let x = window[0] + WIDTH - 31.5 - draw.text_width(&count) / 2.0;
            draw.text(&count, [x.round(), window[1] + 28.0], WHITE, false);
            for (row, entry) in self.rows() {
                self.draw_recipe(draw, row, entry, page, mouse);
            }
        }
        let held = host.screen_menu().and_then(|menu| menu.carried(host).flatten());
        if held.is_none()
            && let Some(stack) = self.pointed(mouse)
        {
            let creative = event.screen.id == "creative";
            let lines: Vec<Text> = ItemResource::of(&stack)
                .tooltip(host, false, creative)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|line| match line {
                    TooltipElement::Text(text, _) => Some(text),
                    _ => None,
                })
                .collect();
            let lines = if lines.is_empty() {
                vec![Text::literal(host.hover_name(&stack))]
            } else {
                lines
            };
            let _ = draw.gui_tooltip(&lines, mouse);
        }
    }

    fn draw_recipe(
        &self,
        draw: &mut dyn DrawContext,
        row: Rect,
        entry: &Entry,
        page: &Page,
        mouse: [f32; 2],
    ) {
        frame(draw, row, 0xFF3A_3A44);
        for (n, choices) in entry.slots.iter().enumerate() {
            let slot = ingredient(row, entry.shape, entry.width, n);
            frame(draw, slot, WELL);
            if let Some(stack) = self.choice(choices, page) {
                draw_stack(draw, stack, slot);
                if inside(mouse, slot) {
                    draw.fill(slot, LIT);
                }
            }
        }
        // An arrow from the ingredients to the result.
        let (x, y) = (row[0] + 66.0, row[1] + 30.0);
        draw.fill([x, y - 1.0, 10.0, 2.0], GREY);
        for step in 0..4 {
            let step = step as f32;
            draw.fill([x + 10.0 + step, y - 4.0 + step, 1.0, 8.0 - 2.0 * step], GREY);
        }
        let slot = result(row);
        frame(draw, slot, WELL);
        draw_stack(draw, &entry.result, slot);
        if inside(mouse, slot) {
            draw.fill(slot, LIT);
        }
        let note = fit(draw, &entry.note, row[2] - 70.0);
        draw.text(&note, [row[0] + 66.0, row[1] + 48.0], GREY, false);
        if entry.station == 0 {
            draw_button(draw, plus(row), "+", mouse, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_match_names_ids_and_mods() {
        let sword = |query| matches(query, &fold("Épée en fer"), "minecraft:iron_sword");
        assert!(sword("") && sword("Épée fer") && sword("EPEE") && sword("epee"));
        assert!(sword("iron") && sword("Iron") && sword("IRON"));
        assert!(sword("@mine sword") && sword("minecraft:iron"));
        assert!(!sword("@other sword") && !sword("gold"));
        assert_eq!(fold("Œuf"), "oeuf");
    }

    #[test]
    fn craft_finds_the_crafting_table_and_not_every_vanilla_item() {
        for query in ["craft", "Craft", "CRAFT"] {
            assert!(matches(query, "crafting table", "minecraft:crafting_table"));
            assert!(!matches(query, "stone", "minecraft:stone"));
        }
    }

    #[test]
    fn patterns_keep_their_holes() {
        let (size, cells) = pattern(&["##", " #"]).unwrap();
        assert_eq!((size, cells), ((2, 2), vec![true, true, false, true]));
        assert_eq!(pattern(&["####"]), None);
    }

    #[test]
    fn the_list_fits_beside_the_window_and_scrolls_to_its_last_row() {
        let list = |w: f32| List::new([(w - 176.0) / 2.0, 37.0, 176.0, 166.0], [w, 240.0]);
        assert_eq!(list(427.0).unwrap().columns, 6);
        assert_eq!(list(900.0).unwrap().columns, 9);
        assert_eq!(list(190.0), None);
        let list = list(427.0).unwrap();
        assert!(list.x >= (427.0 + 176.0) / 2.0);
        assert!(list.y + list.area()[3] <= list.search[1]);
        assert_eq!(list.last_row(list.columns * list.rows), 0);
        assert_eq!(list.last_row(list.columns * list.rows + 1), 1);
        assert_eq!(list.at([list.x + SLOT + 1.0, list.y + 1.0]), Some(1));
    }

    #[test]
    fn the_window_fits_small_screens_and_its_parts_dont_overlap() {
        for screen in [[320.0, 240.0], [427.0, 240.0], [960.0, 540.0]] {
            let (window, each) = window(screen);
            assert!(window[1] >= 0.0 && window[1] + window[3] <= screen[1]);
            let last = row(window, each - 1);
            assert!(last[1] + last[3] <= window[1] + window[3]);
            let cell = ingredient(last, Shape::Grid, 3, 8);
            assert!(cell[1] + cell[3] <= last[1] + last[3]);
            assert!(cell[0] + cell[2] <= result(last)[0]);
            assert!(plus(last)[0] + 14.0 <= last[0] + last[2]);
            assert!(tab(window, STATIONS.len() - 1)[0] + SLOT <= button(window, Button::Previous)[0]);
        }
    }

    #[test]
    fn typing_only_reaches_the_search_box_when_it_is_focused() {
        let mut viewer = Viewer { ready: true, ..Viewer::default() };
        viewer.place = Some(([125.0, 37.0, 176.0, 166.0], [427.0, 240.0]));
        assert!(!viewer.typed('C', false));
        let search = viewer.list().unwrap().search;
        assert!(viewer.press([search[0] + 2.0, search[1] + 2.0], 0, false));
        assert!(viewer.held(0, true) && !viewer.held(0, true));
        for c in "Craft".chars() {
            assert!(viewer.typed(c, false));
        }
        assert_eq!(viewer.query, "Craft");
        assert!(!viewer.press([130.0, 40.0], 0, false));
        assert!(!viewer.typed('x', false));
    }
}
