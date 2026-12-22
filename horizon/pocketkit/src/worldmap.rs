//! The automatic map: land is recorded as the player explores, kept on disk per world, and
//! shown full screen.
use crate::settings::{self, ID, WORLD_MAP};
use mod_api::{prelude::*, *};
use std::collections::HashMap;

/// A region's side in blocks, and the texture's in pixels.
const REGION: i32 = 512;
const TEXTURE: u32 = 512;
/// Chunks recorded around the player, and how many each tick.
const RADIUS: i32 = 8;
const PER_TICK: usize = 2;
const SAVE_TICKS: u32 = 1200;
/// Regions kept in memory before clean ones are let go.
const KEPT: usize = 32;
const ZOOMS: [f64; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
const SPRITE: &str = "pocketkit:map";
const EMPTY: [u8; 4] = [18, 18, 24, 255];

/// A square of recorded land: vanilla's packed map colour of each block, 0 where unexplored.
struct Region {
    colors: Vec<u8>,
    dirty: bool,
}

#[derive(Default)]
pub struct WorldMap {
    /// `<world>/<dimension>` in the mod's data folder; none where there is nothing to map.
    place: Option<String>,
    regions: HashMap<(i32, i32), Region>,
    palette: Vec<[u8; 4]>,
    cursor: usize,
    ticks: u32,
    zoom: usize,
    center: [f64; 2],
    changed: bool,
    texture: bool,
    pub close: bool,
}

/// A name that is safe as a folder on every system, and still unique.
pub fn folder(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .take(40)
        .collect();
    let hash = name
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("w_{clean}_{:08x}", hash as u32)
}

/// The packed map colour: vanilla shades a block by its height against its northern neighbour.
pub fn shade(color: u8, height: i32, north: Option<i32>) -> u8 {
    let brightness = match north {
        Some(n) if height > n => 2,
        Some(n) if height < n => 0,
        _ => 1,
    };
    if color == 0 { 0 } else { color.wrapping_mul(4) + brightness }
}

fn region_of(x: i32, z: i32) -> ((i32, i32), usize) {
    let at = (x.div_euclid(REGION), z.div_euclid(REGION));
    let index = z.rem_euclid(REGION) * REGION + x.rem_euclid(REGION);
    (at, index as usize)
}

impl WorldMap {
    pub fn new() -> Self {
        Self { zoom: 2, ..Self::default() }
    }

    fn file(&self, (x, z): (i32, i32)) -> Option<ConfigPath> {
        ConfigPath::new(&format!("map/{}/{x}_{z}.bin", self.place.as_ref()?)).ok()
    }

    /// The region at `at`, read from disk the first time.
    fn region(&mut self, host: &dyn ClientHost, at: (i32, i32)) -> &mut Region {
        if !self.regions.contains_key(&at) {
            let size = (REGION * REGION) as usize;
            let colors = self
                .file(at)
                .and_then(|f| host.data_files().read(&f).ok())
                .filter(|bytes| bytes.len() == size)
                .unwrap_or_else(|| vec![0; size]);
            self.regions.insert(at, Region { colors, dirty: false });
        }
        self.regions.get_mut(&at).expect("just added")
    }

    /// Writes at most `count` changed regions.
    fn save(&mut self, host: &dyn ClientHost, count: usize) {
        let dirty: Vec<_> =
            self.regions.iter().filter(|(_, r)| r.dirty).map(|(&k, _)| k).take(count).collect();
        for at in dirty {
            let Some(file) = self.file(at) else { return };
            let Some(region) = self.regions.get_mut(&at) else { continue };
            if let Err(error) = host.data_files().write(&file, &region.colors) {
                eprintln!("[pocketkit] map not saved: {error:?}");
            }
            region.dirty = false;
        }
    }

    /// Leaving a world or dimension: keep what was recorded.
    pub fn leave(&mut self, host: &dyn ClientHost) {
        self.save(host, usize::MAX);
        self.regions.clear();
        self.place = None;
    }

    fn arrive(&mut self, host: &dyn ClientHost) -> Option<()> {
        let session = host.client_session();
        let dimension = session.client_level()?.dimension().id(host)?;
        // The Nether's surface is its bedrock roof: the minimap shows its caves instead.
        if dimension == "minecraft:the_nether" {
            self.leave(host);
            return None;
        }
        let server = session.client_server()?;
        let world = server
            .save_folder
            .map(|s| format!("save:{s}"))
            .or(server.address.map(|a| format!("server:{a}")))?;
        let place = format!("{}/{}", folder(&world), folder(&dimension));
        if self.place.as_ref() != Some(&place) {
            self.leave(host);
            self.place = Some(place);
        }
        Some(())
    }

    /// `editing`: the mod's open screen is the HUD editor, not the map.
    pub fn tick(&mut self, host: &mut dyn ClientHost, open: bool, editing: bool) {
        let shown = host.mod_screen() == Some(ID) && !editing;
        if !settings::on(host, WORLD_MAP) {
            if shown {
                host.mod_screen_close(ID);
            }
            if self.place.is_some() {
                self.leave(host);
            }
            return;
        }
        let position = host.local_player().and_then(|p| p.entity().position(host));
        let Some([x, _, z]) = position.filter(|_| self.arrive(host).is_some()) else {
            self.close = false;
            if shown {
                host.mod_screen_close(ID);
            } else if open && position.is_some() {
                let line = Text::translate("pocketkit.map.unavailable", Vec::new());
                let _ = host.show_action_bar(line);
            }
            return;
        };
        if self.palette.is_empty() {
            self.palette = (0..=255)
                .map(|p| host.block_states().map_color_rgba(p).unwrap_or(EMPTY))
                .collect();
            self.palette[0] = EMPTY;
        }
        let (cx, cz) = ((x.floor() as i32) >> 4, (z.floor() as i32) >> 4);
        for _ in 0..PER_TICK {
            let side = (2 * RADIUS + 1) as usize;
            let at = self.cursor % (side * side);
            self.cursor = at + 1;
            let (dx, dz) = ((at % side) as i32 - RADIUS, (at / side) as i32 - RADIUS);
            self.record(host, cx + dx, cz + dz);
        }
        self.ticks += 1;
        if self.ticks >= SAVE_TICKS {
            // One file a tick, so saving never causes a hitch.
            self.save(host, 1);
            if !self.regions.values().any(|r| r.dirty) {
                self.ticks = 0;
                if self.regions.len() > KEPT && !shown {
                    self.regions.clear();
                }
            }
        }
        if std::mem::take(&mut self.close) && shown {
            host.mod_screen_close(ID);
        } else if open && !shown && !editing && host.mod_screen_open(ID) {
            self.center = [x, z];
            self.changed = true;
        } else if shown && self.changed {
            self.changed = false;
            self.upload(host);
        }
    }

    /// Records one chunk's surface, if the client holds it.
    fn record(&mut self, host: &dyn ClientHost, cx: i32, cz: i32) {
        let (x0, z0) = (cx * 16, cz * 16);
        // One row more to the north, for the shading.
        let columns: Vec<(i32, i32)> =
            (-1..16).flat_map(|z| (0..16).map(move |x| (x0 + x, z0 + z))).collect();
        let Ok(surface) = host.client_surface_columns(&columns, Heightmap::WorldSurface) else {
            return;
        };
        let mut changed = false;
        for (i, column) in surface.iter().enumerate().skip(16) {
            let Some(column) = column else { continue };
            let color = host.block_states().map_color(column.block).unwrap_or(0);
            let north = surface[i - 16].as_ref().map(|c| c.height);
            let packed = shade(color, column.height, north);
            let (x, z) = columns[i];
            let (at, index) = region_of(x, z);
            let region = self.region(host, at);
            if packed != 0 && region.colors[index] != packed {
                region.colors[index] = packed;
                region.dirty = true;
                changed = true;
            }
        }
        self.changed |= changed;
    }

    /// Blocks per pixel.
    fn scale(&self) -> f64 {
        ZOOMS[self.zoom]
    }

    fn upload(&mut self, host: &mut dyn ClientHost) {
        let (side, scale) = (TEXTURE as usize, self.scale());
        let [left, top] = self.center.map(|c| c - TEXTURE as f64 / 2.0 * scale);
        let mut image = Vec::with_capacity(side * side * 4);
        // Load what is in view first, then read it without touching the disk.
        let last = (TEXTURE - 1) as f64 * scale;
        let ((rx0, rz0), _) = region_of(left.floor() as i32, top.floor() as i32);
        let ((rx1, rz1), _) = region_of((left + last).floor() as i32, (top + last).floor() as i32);
        for rz in rz0..=rz1 {
            for rx in rx0..=rx1 {
                self.region(host, (rx, rz));
            }
        }
        for py in 0..side {
            let z = (top + py as f64 * scale).floor() as i32;
            let mut held: Option<((i32, i32), &Region)> = None;
            for px in 0..side {
                let (at, index) = region_of((left + px as f64 * scale).floor() as i32, z);
                if held.is_none_or(|(k, _)| k != at) {
                    held = self.regions.get(&at).map(|r| (at, r));
                }
                let packed = held.map_or(0, |(_, r)| r.colors[index]);
                image.extend_from_slice(&self.palette[packed as usize]);
            }
        }
        let Ok(id) = Identifier::parse(SPRITE) else { return };
        let result = if self.texture {
            host.update_dynamic_texture(&id, TEXTURE, TEXTURE, &image)
        } else {
            host.create_dynamic_texture(&id, TEXTURE, TEXTURE, &image)
        };
        match result {
            Ok(()) => self.texture = true,
            Err(error) => eprintln!("[pocketkit] map image: {error:?}"),
        }
    }

    pub fn drag(&mut self, [dx, dy]: [f32; 2]) {
        let scale = self.scale();
        self.center[0] -= f64::from(dx) * scale;
        self.center[1] -= f64::from(dy) * scale;
        self.changed = true;
    }

    pub fn wheel(&mut self, by: f64) {
        let zoom = if by > 0.0 { self.zoom.saturating_sub(1) } else { self.zoom + 1 };
        self.zoom = zoom.min(ZOOMS.len() - 1);
        self.changed = true;
    }

    pub fn draw(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        let [w, h] = draw.size();
        draw.fill([0.0, 0.0, w, h], 0xFF12_1218);
        let side = TEXTURE as f32;
        let (sw, sh) = (w.min(side).floor(), h.min(side).floor());
        let (x, y) = (((w - sw) / 2.0).floor(), ((h - sh) / 2.0).floor());
        // The texture's middle is the view's centre.
        let src = [((side - sw) / 2.0).floor(), ((side - sh) / 2.0).floor(), sw, sh];
        if self.texture {
            draw.sprite(SPRITE, src, [x, y, sw, sh], None);
        }
        let origin = [x - src[0] + side / 2.0, y - src[1] + side / 2.0];
        let scale = self.scale();
        if let Some([px, _, pz]) = host.local_player().and_then(|p| p.entity().position(host)) {
            let at = [
                origin[0] + ((px - self.center[0]) / scale) as f32,
                origin[1] + ((pz - self.center[1]) / scale) as f32,
            ];
            draw.fill([at[0] - 3.0, at[1] - 3.0, 6.0, 6.0], 0xFF00_0000);
            draw.fill([at[0] - 2.0, at[1] - 2.0, 4.0, 4.0], 0xFFFF_3030);
        }
        let under = [0, 1].map(|i| {
            (self.center[i] + f64::from(mouse[i] - origin[i]) * scale).floor().to_string()
        });
        let title = settings::text(host, "pocketkit.map.title");
        let place = settings::text_with(host, "pocketkit.map.cursor", &[&under[0], &under[1]]);
        let help = settings::text(host, "pocketkit.map.help");
        draw.fill([0.0, 0.0, w, 14.0], 0xC000_0000);
        draw.text(&title, [6.0, 3.0], 0xFFFF_FFFF, true);
        let end = w - draw.text_width(&place) - 6.0;
        draw.text(&place, [end, 3.0], 0xFFFF_FFFF, true);
        draw.fill([0.0, h - 14.0, w, 14.0], 0xC000_0000);
        draw.text(&help, [6.0, h - 11.0], 0xFFAA_AAAA, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_land_in_their_region_on_both_sides_of_zero() {
        assert_eq!(region_of(0, 0), ((0, 0), 0));
        assert_eq!(region_of(511, 1), ((0, 0), 1023));
        assert_eq!(region_of(-1, -1), ((-1, -1), 512 * 512 - 1));
    }

    #[test]
    fn shading_follows_the_northern_neighbour() {
        assert_eq!(shade(1, 70, Some(69)), 6);
        assert_eq!(shade(1, 70, Some(70)), 5);
        assert_eq!(shade(1, 70, Some(71)), 4);
        assert_eq!(shade(0, 70, Some(1)), 0);
    }

    #[test]
    fn world_folders_are_safe_and_distinct() {
        assert_ne!(folder("save:My World"), folder("save:My_World"));
        for name in ["save:Été / ..", "server:[::1]:25565", "con"] {
            assert!(ConfigPath::new(&folder(name)).is_ok(), "{name}");
        }
    }

    #[test]
    fn zoom_stays_in_range() {
        let mut map = WorldMap::new();
        (0..20).for_each(|_| map.wheel(1.0));
        assert_eq!(map.scale(), 0.25);
        (0..20).for_each(|_| map.wheel(-1.0));
        assert_eq!(map.scale(), 8.0);
    }
}
