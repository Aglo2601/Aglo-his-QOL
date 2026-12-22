//! PocketKit: a minimap and automatic map, coordinates, durability, zoom, sprint toggle, veinminer, block info,
//! a recipe viewer, item scrolling, inventory sorting and enchantment descriptions in one mod.
//! Each has its own switch in Options > Mods.
mod durability;
mod editor;
mod enchants;
mod hud;
#[cfg(test)]
mod lang_tests;
mod plan;
mod recipes;
mod settings;
mod sorting;
mod tweaks;
mod vein_blocks;
mod veinminer;
mod worldmap;
mod zoom;

use mod_api::*;
use settings::{ID, on};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Counts one press of a key once, however long it is held (the game repeats a held key's clicks).
#[derive(Default)]
struct Press {
    held: bool,
}

impl Press {
    fn pressed(&mut self, host: &mut dyn ClientHost, key: &str) -> bool {
        let mut clicked = false;
        while host.consume_click(ID, key) {
            clicked = true;
        }
        self.update(clicked, host.is_down(ID, key))
    }

    fn update(&mut self, clicked: bool, down: bool) -> bool {
        let new = clicked && !self.held;
        self.held = down;
        new
    }
}

#[derive(Default)]
struct Client {
    map: Option<worldmap::WorldMap>,
    viewer: recipes::Viewer,
    tweaks: tweaks::TweaksState,
    sprinting: bool,
    sort: bool,
    zoom: zoom::Zoomer,
    sprint_key: Press,
    coords_key: Press,
    vein_add_key: Press,
    vein_remove_key: Press,
    hud_key: Press,
}

impl Client {
    fn map(&mut self) -> &mut worldmap::WorldMap {
        self.map.get_or_insert_with(worldmap::WorldMap::new)
    }
}

#[derive(Default)]
struct PocketKit {
    client: Mutex<Client>,
    /// The recipe window is open. Apart from `client`: drawing a tooltip asks for it.
    recipes_open: AtomicBool,
    veins: veinminer::VeinMiner,
    editor: Mutex<editor::Editor>,
    /// The mod's open screen is the HUD editor, not the map.
    editing: AtomicBool,
    /// The pause menu's button was clicked: open the editor on the next tick.
    edit_soon: AtomicBool,
}

impl PocketKit {
    fn client(&self) -> MutexGuard<'_, Client> {
        self.client.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn editor(&self) -> MutexGuard<'_, editor::Editor> {
        self.editor.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The HUD editor is on the screen.
    fn editing(&self, host: &dyn ClientHost) -> bool {
        self.editing.load(Relaxed) && host.mod_screen() == Some(ID)
    }

    /// Opens the HUD editor when asked to and notices when it was closed. No lock is held while
    /// the screens change, as that runs this mod's own hooks.
    fn tick_editor(&self, host: &mut dyn ClientHost) -> bool {
        let key = self.client().hud_key.pressed(host, settings::KEY_HUD);
        let button = self.edit_soon.swap(false, Relaxed);
        if button && host.current_screen().is_some() {
            host.close_screen();
        }
        if (key || button) && host.mod_screen().is_none() && host.mod_screen_open(ID) {
            self.editing.store(true, Relaxed);
        }
        let open = self.editing(host);
        self.editing.store(open, Relaxed);
        self.editor().tick(host, open);
        open
    }
}

/// Whether a key or mouse button is the one bound to sorting.
fn is_sort_key(host: &dyn ClientHost, pressed: &str, modifiers: u32) -> bool {
    host.mod_key(ID, settings::KEY_SORT).is_some_and(|(key, held)| {
        key == pressed && key != "key.keyboard.unknown" && held.bits & 15 == modifiers & 15
    })
}

/// The wheel's movement for moving items. Reversed, scrolling up sends items away (from the
/// inventory to the hotbar) and scrolling down brings them back.
fn scroll_way(host: &dyn ClientHost, dy: f64) -> f64 {
    if host.setting_bool(settings::SCROLL_REVERSE).unwrap_or(true) { -dy } else { dy }
}

fn button_name(button: i32) -> String {
    match button {
        0 => "key.mouse.left".into(),
        1 => "key.mouse.right".into(),
        2 => "key.mouse.middle".into(),
        n => format!("key.mouse.{}", n + 1),
    }
}

#[mod_api::horizon_mod]
impl Hooks for PocketKit {
    fn register(&self, reg: &mut dyn Registrar, _: &RegistrationContext) {
        settings::register(reg);
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let editing = self.tick_editor(host);
        let mut client = self.client();
        // Sprint: hold the game's own sprint key down while it is on.
        if client.sprint_key.pressed(host, settings::KEY_SPRINT) && on(host, settings::SPRINT) {
            client.sprinting = !client.sprinting;
            if !client.sprinting {
                set_sprint(host, false);
            }
        }
        if client.sprinting && !on(host, settings::SPRINT) {
            client.sprinting = false;
            set_sprint(host, false);
        }
        if client.sprinting {
            set_sprint(host, true);
        }
        // The key flips the same switch as the Config page, so the two always agree.
        if client.coords_key.pressed(host, settings::KEY_COORDS) {
            let show = !on(host, settings::COORDS);
            host.set_setting(ID, settings::COORDS, if show { "true" } else { "false" });
        }
        let add = client.vein_add_key.pressed(host, settings::KEY_VEIN_ADD);
        let remove = client.vein_remove_key.pressed(host, settings::KEY_VEIN_REMOVE);
        if add != remove && on(host, settings::VEIN) {
            self.veins.blocks.change(host, add);
        }
        client.zoom.follow(host);
        let open = host.consume_click(ID, settings::KEY_MAP);
        client.map().tick(host, open, editing);
        let fill = client.viewer.tick(host);
        let menu = host.screen_menu();
        if menu.is_none() {
            client.tweaks.reset();
        }
        if std::mem::take(&mut client.sort)
            && let Some(menu) = menu
        {
            sorting::sort_hovered_section(host, menu);
        }
        drop(client);
        if let Some((recipe, all)) = fill {
            host.transfer_recipe_id(&recipe, all);
        }
    }

    fn client_level_unload(&self, host: &mut dyn ClientHost, _: &mut ClientLevelUnloadEvent<'_>) {
        let mut client = self.client();
        client.map().leave(host);
        client.viewer.refresh();
    }

    fn client_stopping(&self, host: &mut dyn ClientHost, _: &mut ClientStoppingEvent) {
        self.client().map().leave(host);
    }

    fn minimap(&self, host: &dyn ClientHost, _: &mut MinimapEvent) -> Option<Minimap> {
        if !on(host, settings::MINIMAP) || self.editing(host) {
            return None;
        }
        let corner = match host.setting_choice(settings::MAP_CORNER) {
            Some(1) => Corner::TopLeft,
            Some(2) => Corner::BottomRight,
            Some(3) => Corner::BottomLeft,
            _ => Corner::TopRight,
        };
        Some(Minimap {
            corner,
            size: host.setting_f64(settings::MAP_SIZE).unwrap_or(80.0) as f32,
            blocks_per_pixel: host.setting_f64(settings::MAP_ZOOM).unwrap_or(1.0) as f32,
            rotate: host.setting_bool(settings::MAP_ROTATE).unwrap_or(false),
            round: host.setting_bool(settings::MAP_ROUND).unwrap_or(false),
        })
    }

    fn zoom(&self, host: &dyn ClientHost, _: &mut ZoomEvent) -> Option<Zoom> {
        let mut client = self.client();
        client.zoom.follow(host);
        client.zoom.view()
    }

    /// While zooming, the wheel changes the zoom instead of the hotbar slot.
    fn mouse_scrolling(&self, host: &mut dyn ClientHost, event: &mut MouseScrollingEvent) -> Flow {
        let mut client = self.client();
        client.zoom.follow(host);
        if client.zoom.wheel(event.scroll[1] as f32) { Flow::Cancel } else { Flow::Continue }
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if self.editing(host) {
            return;
        }
        let sprinting = self.client().sprinting;
        let spots = self.editor().spots();
        hud::draw(host, event.draw, sprinting, &spots);
    }

    /// A button for the HUD editor in the pause menu's corner.
    fn screen_widgets(&self, _: &dyn ClientHost, event: &mut ScreenWidgetsEvent<'_>) {
        if event.screen.id == "paused" {
            let label = Text::translate("pocketkit.hud.button", Vec::new());
            event.widgets.push(ScreenWidget::button("edit_hud", label, [4.0, 4.0, 130.0, 20.0]));
        }
    }

    fn screen_widget_click(
        &self,
        _: &dyn ClientHost,
        event: &mut ScreenWidgetClickEvent<'_>,
    ) -> Option<bool> {
        let ours = event.id == "edit_hud";
        if ours {
            self.edit_soon.store(true, Relaxed);
        }
        Some(ours)
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        self.veins.break_block(host, event)
    }

    fn block_drops(&self, _: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        self.veins.block_drops(event);
        Flow::Continue
    }

    /// Sends data packs' recipes to the player's recipe viewer.
    fn datapack_sync(&self, host: &mut dyn ServerHost, event: &mut DatapackSyncEvent<'_>) {
        for kind in host.recipe_types().iter() {
            if !event.recipe_types.contains(kind) {
                event.recipe_types.push(kind.clone());
            }
        }
    }

    fn recipes_received(&self, _: &mut dyn ClientHost, _: &mut RecipesReceivedEvent<'_>) {
        self.client().viewer.refresh();
    }

    /// The covered slots' tooltips stay out of the recipe window.
    fn render_tooltip_pre(&self, _: &dyn ClientHost, event: &mut RenderTooltipPreEvent<'_>) -> Flow {
        if event.stack.is_some() && self.recipes_open.load(Relaxed) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if self.editing(host) {
            self.editor().press(host, event.screen.mouse, event.button);
            return Flow::Cancel;
        }
        let shift = event.modifiers & 1 != 0;
        if recipes::is_inventory(event.screen)
            && self.client().viewer.press(event.screen.mouse, event.button, shift)
        {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> Flow {
        if self.editing(host) {
            self.editor().release(host, event.screen.mouse, event.button);
            // The release of the click that opened the editor is the game's.
            return Flow::Continue;
        }
        if recipes::is_inventory(event.screen) && self.client().viewer.held(event.button, true) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_char_typed_pre(
        &self,
        _: &dyn ClientHost,
        event: &mut ScreenCharTypedPreEvent<'_>,
    ) -> Flow {
        if recipes::is_inventory(event.screen)
            && self.client().viewer.typed(event.c, event.field.is_some())
        {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn item_tooltip(&self, host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
        if on(host, settings::ENCHANTS) {
            enchants::tooltip(host, event);
        }
    }

    fn screen_render_foreground(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenRenderForegroundEvent<'_>,
    ) {
        if recipes::is_inventory(event.screen) {
            let mut client = self.client();
            client.viewer.draw_list(host, event);
            self.recipes_open.store(client.viewer.is_open(), Relaxed);
        }
        if event.screen.id != "inventory" {
            return;
        }
        if on(host, settings::SORT)
            && let Some(menu) = host.screen_menu()
        {
            sorting::draw_sort_buttons(host, menu, event.screen.mouse, event.draw);
        }
    }

    fn container_mouse_input_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ContainerMouseInputPreEvent,
    ) -> Flow {
        let (menu, shift) = (event.menu, event.modifiers & 1 != 0);
        let (scroll, sort) = (on(host, settings::SCROLL), on(host, settings::SORT));
        let mut client = self.client();
        let taken = match event.input {
            ContainerMouseInput::Scroll([_, dy]) => {
                let way = scroll_way(host, dy);
                scroll && dy != 0.0 && client.tweaks.on_scroll(host, menu, way)
            }
            ContainerMouseInput::Button { button, pressed: false } => {
                client.tweaks.on_release(button)
            }
            ContainerMouseInput::Button { button, .. } => {
                let cursor = host.cursor();
                // In creative the middle button copies a stack: leave it alone.
                let creative =
                    host.local_player().is_some_and(|p| p.is_creative(host) == Some(true));
                (sort
                    && !creative
                    && is_sort_key(host, &button_name(button), event.modifiers)
                    && menu.hovered_slot(host).is_some()
                    && sorting::sort_hovered_section(host, menu))
                    || (sort && button == 0 && sorting::handle_button_press(host, menu, cursor))
                    || (scroll
                        && matches!(button, 0 | 1)
                        && client.tweaks.on_press(host, menu, button == 1, shift))
            }
            ContainerMouseInput::Drag { .. } => scroll && client.tweaks.on_drag(host, menu, shift),
            _ => false,
        };
        if taken { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_key_pressed_post(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPostEvent<'_>,
    ) -> Flow {
        if event.screen.id == "inventory"
            && !event.repeat
            && on(host, settings::SORT)
            && is_sort_key(host, event.key, event.modifiers)
        {
            self.client().sort = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if self.editing(host) {
            self.editor().draw(host, event.draw, event.screen.mouse);
        } else if host.mod_screen() == Some(ID) {
            self.client().map().draw(host, event.draw, event.screen.mouse);
        } else if recipes::is_inventory(event.screen) {
            self.client().viewer.draw_window(host, event);
        }
    }

    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(ID) {
            let ours = recipes::is_inventory(event.screen)
                && self.client().viewer.held(event.button, false);
            return if ours { Flow::Cancel } else { Flow::Continue };
        }
        if !self.editing(host) {
            self.client().map().drag(event.delta);
        }
        Flow::Cancel
    }

    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(ID) {
            let ours = recipes::is_inventory(event.screen)
                && self.client().viewer.wheel(event.screen.mouse, event.scroll[1]);
            return if ours { Flow::Cancel } else { Flow::Continue };
        }
        if event.scroll[1] != 0.0 && !self.editing(host) {
            self.client().map().wheel(event.scroll[1]);
        }
        Flow::Cancel
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        if self.editing(host) {
            if event.key == "key.keyboard.r" && !event.repeat {
                self.editor().reset();
                return Flow::Cancel;
            }
            return Flow::Continue;
        }
        if host.mod_screen() == Some(ID)
            && !event.repeat
            && host.mod_key(ID, settings::KEY_MAP).is_some_and(|(key, _)| key == event.key)
        {
            self.client().map().close = true;
            return Flow::Cancel;
        }
        if host.mod_screen().is_none()
            && recipes::is_inventory(event.screen)
            && self.client().viewer.key(host, event.key, event.repeat, event.screen.mouse)
        {
            return Flow::Cancel;
        }
        Flow::Continue
    }
}

/// Holds or lets go of the sprint key, also when the game's own Sprint option is "Toggle",
/// where a second press would switch it off again.
fn set_sprint(host: &mut dyn ClientHost, down: bool) {
    let Ok(Some(now)) = host.mapping("key.sprint") else { return };
    if now.down == down {
        return;
    }
    let _ = host.set_mapping_down("key.sprint", down);
    if !down && matches!(host.mapping("key.sprint"), Ok(Some(k)) if k.down) {
        // A toggled key only switches on a press.
        let _ = host.set_mapping_down("key.sprint", true);
    }
}

#[cfg(test)]
mod tests {
    use super::Press;

    #[test]
    fn holding_a_key_counts_as_one_press() {
        let mut key = Press::default();
        assert!(key.update(true, true));
        assert!(!key.update(true, true));
        assert!(!key.update(false, false));
        // A tap let go before the tick still counts, each time.
        assert!(key.update(true, false));
        assert!(key.update(true, false));
    }
}
