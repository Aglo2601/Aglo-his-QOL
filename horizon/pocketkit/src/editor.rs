//! The HUD editor: a screen on which each part of the display is dragged where it belongs and
//! switched on or off. Dragged spots are kept in `horizon-mod-data/pocketkit/hud_positions.txt`.
use crate::hud::{self, Element};
use crate::settings::{self, ID};
use mod_api::*;
use std::collections::BTreeMap;

const FILE: &str = "hud_positions.txt";
/// How near an edge or the middle a part snaps to it.
const SNAP: f32 = 4.0;

/// Where a part was dragged: how far across the free space, 0 to 1 each way, so it stays at its
/// edge or in the middle whatever the window's size.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spot {
    at: [f32; 2],
    /// The position picked in Config at the time. Picking another there drops the spot.
    base: usize,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Spots(BTreeMap<Element, Spot>);

impl Spots {
    /// One part a line: its name, across, down, and its Config position.
    fn parse(text: &str) -> Self {
        let line = |line: &str| {
            let mut words = line.split_whitespace();
            let name = words.next()?;
            let element = Element::ALL.into_iter().find(|e| e.toggle() == name)?;
            let mut part = || words.next()?.parse::<f32>().ok().filter(|v| (0.0..=1.0).contains(v));
            let at = [part()?, part()?];
            Some((element, Spot { at, base: words.next()?.parse().ok()? }))
        };
        Self(text.lines().filter_map(line).collect())
    }

    fn write(&self) -> String {
        let line = |(e, s): (&Element, &Spot)| {
            format!("{} {:.4} {:.4} {}\n", e.toggle(), s.at[0], s.at[1], s.base)
        };
        self.0.iter().map(line).collect()
    }

    /// Where a part was dragged, unless Config moved it since.
    pub fn get(&self, element: Element, base: usize) -> Option<[f32; 2]> {
        self.0.get(&element).filter(|s| s.base == base).map(|s| s.at)
    }
}

/// `at` as a share of the room a part of this size has to move in.
fn share(at: [f32; 2], size: [f32; 2], screen: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|i| {
        let room = screen[i] - size[i];
        if room > 0.0 { (at[i] / room).clamp(0.0, 1.0) } else { 0.0 }
    })
}

/// Kept on the screen, and drawn to its edges and middle when near.
fn snap(at: [f32; 2], size: [f32; 2], screen: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|i| {
        let room = (screen[i] - size[i]).max(0.0);
        let to = [0.0, room / 2.0, room].into_iter().find(|v| (at[i] - v).abs() <= SNAP);
        to.unwrap_or(at[i]).clamp(0.0, room)
    })
}

/// The minimap's corner, as its setting's index, nearest to a point.
fn corner(point: [f32; 2], screen: [f32; 2]) -> usize {
    let (left, bottom) = (point[0] < screen[0] / 2.0, point[1] >= screen[1] / 2.0);
    usize::from(left) + 2 * usize::from(bottom)
}

struct Drag {
    element: Element,
    /// Where on the part it was grabbed, and where the mouse was.
    grip: [f32; 2],
    from: [f32; 2],
    moved: bool,
}

#[derive(Default)]
pub struct Editor {
    spots: Spots,
    loaded: bool,
    changed: bool,
    drag: Option<Drag>,
    /// What was last drawn where, the topmost last.
    boxes: Vec<(Element, [f32; 4])>,
    screen: [f32; 2],
    /// Settings to write on the next tick.
    writes: Vec<(&'static str, String)>,
}

fn inside([x, y, w, h]: [f32; 4], [mx, my]: [f32; 2]) -> bool {
    mx >= x && my >= y && mx < x + w && my < y + h
}

fn path() -> Option<ConfigPath> {
    ConfigPath::new(FILE).ok()
}

impl Editor {
    pub fn spots(&self) -> Spots {
        self.spots.clone()
    }

    /// Reads the file once and keeps what the player changed.
    pub fn tick(&mut self, host: &mut dyn ClientHost, open: bool) {
        if !self.loaded {
            self.loaded = true;
            let bytes = path().and_then(|p| host.data_files().read(&p).ok()).unwrap_or_default();
            self.spots = Spots::parse(&String::from_utf8_lossy(&bytes));
        }
        if !open {
            self.drag = None;
            self.boxes.clear();
        }
        for (key, value) in std::mem::take(&mut self.writes) {
            host.set_setting(ID, key, &value);
        }
        if std::mem::take(&mut self.changed) {
            let text = self.spots.write();
            let saved = path().is_some_and(|p| host.data_files().write(&p, text.as_bytes()).is_ok());
            if !saved {
                let line = Text::translate("pocketkit.hud.not_saved", Vec::new());
                let _ = host.chat_line(line);
            }
        }
    }

    fn under(&self, mouse: [f32; 2]) -> Option<(Element, [f32; 4])> {
        self.boxes.iter().rev().find(|(_, area)| inside(*area, mouse)).copied()
    }

    pub fn press(&mut self, host: &dyn ClientHost, mouse: [f32; 2], button: i32) {
        let Some((element, [x, y, ..])) = self.under(mouse) else { return };
        match button {
            0 => {
                let grip = [mouse[0] - x, mouse[1] - y];
                self.drag = Some(Drag { element, grip, from: mouse, moved: false });
            }
            1 if self.drag.is_none() => {
                let on = !settings::on(host, element.toggle());
                self.writes.push((element.toggle(), on.to_string()));
            }
            _ => {}
        }
    }

    pub fn release(&mut self, host: &dyn ClientHost, mouse: [f32; 2], button: i32) {
        if button != 0 {
            return;
        }
        let Some(drag) = self.drag.take().filter(|d| d.moved) else { return };
        let Some(&(_, [_, _, w, h])) = self.boxes.iter().find(|(e, _)| *e == drag.element) else {
            return;
        };
        let at = snap([mouse[0] - drag.grip[0], mouse[1] - drag.grip[1]], [w, h], self.screen);
        if drag.element == Element::Minimap {
            let corner = corner([at[0] + w / 2.0, at[1] + h / 2.0], self.screen);
            self.writes.push((settings::MAP_CORNER, corner.to_string()));
            return;
        }
        let spot = Spot {
            at: share(at, [w, h], self.screen),
            base: settings::place_index(host, drag.element),
        };
        self.spots.0.insert(drag.element, spot);
        self.changed = true;
    }

    /// Everything back where it was when the mod was installed. What is off stays off.
    pub fn reset(&mut self) {
        self.drag = None;
        self.spots = Spots::default();
        self.changed = true;
        for element in Element::ALL {
            let default = if element == Element::Minimap { 0 } else { element.default_place() };
            self.writes.push((element.place(), default.to_string()));
        }
    }

    pub fn draw(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        let screen = draw.size();
        self.screen = screen;
        draw.fill([0.0, 0.0, screen[0], screen[1]], 0x9000_0000);
        let widgets = hud::examples(host);
        let mut laid = hud::lay_out(host, draw, &widgets, &self.spots);
        let map = hud::minimap_box(host, screen);
        self.boxes = widgets.iter().zip(&laid).map(|(w, l)| (w.element, l.area)).collect();
        self.boxes.push((Element::Minimap, map));

        if let Some(drag) = &mut self.drag
            && let Some(n) = self.boxes.iter().position(|(e, _)| *e == drag.element)
        {
            drag.moved |= (0..2).any(|i| (mouse[i] - drag.from[i]).abs() > 2.0);
            if drag.moved {
                let [_, _, w, h] = self.boxes[n].1;
                let [x, y] = snap([mouse[0] - drag.grip[0], mouse[1] - drag.grip[1]], [w, h], screen);
                self.boxes[n].1 = [x, y, w, h];
                if let Some(l) = laid.get_mut(n) {
                    l.area = [x, y, w, h];
                    l.right = x + w / 2.0 > screen[0] / 2.0;
                }
            }
        }

        let hovered = self.drag.as_ref().map(|d| d.element).or(self.under(mouse).map(|u| u.0));
        let name = hovered.map(|e| {
            let state = if settings::on(host, e.toggle()) { "on" } else { "off" };
            let name = settings::text(host, &settings::label(e.toggle()));
            settings::text_with(host, &format!("pocketkit.hud.{state}"), &[&name])
        });
        let title = settings::text(host, "pocketkit.hud.title");
        let mut y = (screen[1] / 2.0 - 26.0).floor();
        for (line, color) in [
            (name.unwrap_or(title), 0xFFFF_FFFF),
            (settings::text(host, "pocketkit.hud.move"), 0xFFAA_AAAA),
            (settings::text(host, "pocketkit.hud.switch"), 0xFFAA_AAAA),
            (settings::text(host, "pocketkit.hud.done"), 0xFFAA_AAAA),
        ] {
            let x = ((screen[0] - draw.text_width(&line)) / 2.0).floor();
            draw.text(&line, [x, y], color, true);
            y += 12.0;
        }

        for (widget, l) in widgets.iter().zip(&laid) {
            widget.paint(draw, l);
        }
        for &(element, area) in &self.boxes {
            let on = settings::on(host, element.toggle());
            if element == Element::Minimap {
                draw.fill(area, 0xA030_5030);
                let label = settings::text(host, &settings::label(element.toggle()));
                let x = area[0] + (area[2] - draw.text_width(&label)) / 2.0;
                draw.text(&label, [x.floor(), (area[1] + area[3] / 2.0 - 4.0).floor()], 0xFFFF_FFFF, true);
            }
            if !on {
                draw.fill(area, 0xA000_0000);
            }
            let color = match (hovered == Some(element), on) {
                (true, _) => 0xFFFF_FFFF,
                (_, true) => 0xFF55_FF55,
                (_, false) => 0xFFFF_5555,
            };
            let [x, y, w, h] = area;
            for edge in [[x, y, w, 1.0], [x, y + h - 1.0, w, 1.0], [x, y, 1.0, h], [x + w - 1.0, y, 1.0, h]] {
                draw.fill(edge, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::Place;

    const SCREEN: [f32; 2] = [400.0, 240.0];

    #[test]
    fn spots_survive_saving_and_bad_lines_are_skipped() {
        let mut spots = Spots::default();
        spots.0.insert(Element::Coordinates, Spot { at: [0.5, 0.25], base: 0 });
        spots.0.insert(Element::Durability, Spot { at: [1.0, 0.0], base: 7 });
        assert_eq!(Spots::parse(&spots.write()), spots);
        let odd = "nothing 0 0 0\ncoordinates 2 0 0\ncoordinates NaN 0 0\ndurability 1\n\n";
        assert_eq!(Spots::parse(odd), Spots::default());
    }

    #[test]
    fn picking_another_position_in_config_drops_the_spot() {
        let spots = Spots::parse("coordinates 0.5 0.5 0");
        assert_eq!(spots.get(Element::Coordinates, 0), Some([0.5, 0.5]));
        assert_eq!(spots.get(Element::Coordinates, 3), None);
    }

    #[test]
    fn parts_snap_and_stay_on_the_screen() {
        let size = [80.0, 40.0];
        assert_eq!(snap([-50.0, 500.0], size, SCREEN), [0.0, 200.0]);
        assert_eq!(snap([158.0, 60.0], size, SCREEN), [160.0, 60.0]);
        assert_eq!(share([160.0, 200.0], size, SCREEN), [0.5, 1.0]);
        assert_eq!(share([0.0, 0.0], [500.0, 40.0], SCREEN), [0.0, 0.0]);
    }

    #[test]
    fn the_minimap_goes_to_the_nearest_corner() {
        let near = [[390.0, 5.0], [5.0, 5.0], [390.0, 230.0], [5.0, 230.0]];
        // Top right, top left, bottom right, bottom left: the setting's order.
        assert_eq!(near.map(|p| corner(p, SCREEN)), [0, 1, 2, 3]);
    }

    #[test]
    fn every_position_is_one_of_the_places() {
        for element in Element::ALL {
            assert!(element.default_place() < Place::ALL.len());
        }
    }
}
