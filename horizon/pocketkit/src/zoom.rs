//! Hold a key to zoom in; the mouse wheel zooms further in or out while it is held.
use crate::settings::{self, ID, on};
use mod_api::{ClientHost, Zoom};

pub const LEVEL_DEFAULT: f64 = 4.0;
const MIN: f32 = 1.5;
const MAX: f32 = 20.0;
const STEP: f32 = 1.25;

#[derive(Default)]
pub struct Zoomer {
    /// How far in, while the key is held.
    factor: Option<f32>,
}

impl Zoomer {
    /// Follows the key: pressing it starts at the chosen strength, letting go ends the zoom.
    pub fn follow(&mut self, host: &dyn ClientHost) {
        let held = on(host, settings::ZOOM) && host.playing() && host.is_down(ID, settings::KEY_ZOOM);
        let start = host.setting_f64(settings::ZOOM_LEVEL).unwrap_or(LEVEL_DEFAULT) as f32;
        self.hold(held, start);
    }

    fn hold(&mut self, held: bool, start: f32) {
        self.factor = held.then(|| self.factor.unwrap_or(start.clamp(MIN, MAX)));
    }

    /// Turns the wheel. False when not zooming, so the hotbar keeps the wheel.
    pub fn wheel(&mut self, steps: f32) -> bool {
        let Some(factor) = &mut self.factor else { return false };
        *factor = (*factor * STEP.powf(steps)).clamp(MIN, MAX);
        true
    }

    /// The view to draw. The mouse slows with the zoom, so aiming stays steady.
    pub fn view(&self) -> Option<Zoom> {
        self.factor.map(|factor| Zoom { factor, smooth: true, turn: 1.0 / factor })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooms_only_while_held_and_starts_again_at_the_chosen_strength() {
        let mut zoom = Zoomer::default();
        assert!(zoom.view().is_none());
        zoom.hold(true, 4.0);
        assert!(zoom.wheel(1.0));
        zoom.hold(true, 4.0);
        assert_eq!(zoom.view().unwrap().factor, 5.0);
        zoom.hold(false, 4.0);
        assert!(zoom.view().is_none());
        zoom.hold(true, 4.0);
        assert_eq!(zoom.view().unwrap().factor, 4.0);
    }

    #[test]
    fn the_wheel_stays_in_range_and_is_left_alone_when_not_zooming() {
        let mut zoom = Zoomer::default();
        assert!(!zoom.wheel(1.0));
        zoom.hold(true, 4.0);
        zoom.wheel(100.0);
        assert_eq!(zoom.view().unwrap().factor, MAX);
        zoom.wheel(-100.0);
        assert_eq!(zoom.view().unwrap().factor, MIN);
    }
}
