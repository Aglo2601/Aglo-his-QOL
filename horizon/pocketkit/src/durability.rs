//! How many uses the held items and worn armour have left.
use crate::hud::{Element, Row, Widget};
use crate::settings::DURABILITY_PERCENT;
use mod_api::*;

/// At this share of its uses or less an item counts as about to break.
const LOW: f32 = 0.1;

/// Uses left and the most there are, for something that wears out.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wear {
    left: u32,
    max: u32,
}

impl Wear {
    pub fn new(damage: u32, max: u32) -> Option<Self> {
        (max > 0).then_some(Self { left: max.saturating_sub(damage), max })
    }

    fn share(self) -> f32 {
        self.left as f32 / self.max as f32
    }

    pub fn low(self) -> bool {
        self.share() <= LOW
    }

    /// Green when new through yellow to red, as the item's own bar.
    pub fn color(self) -> u32 {
        let share = self.share().clamp(0.0, 1.0);
        let part = |v: f32| (v.clamp(0.0, 1.0) * 170.0) as u32 + 85;
        0xFF00_0055 | part(2.0 - 2.0 * share) << 16 | part(2.0 * share) << 8
    }

    pub fn text(self, percent: bool) -> String {
        if percent {
            // Rounded up, so only a used-up item reads 0%.
            format!("{}%", (self.share() * 100.0).ceil())
        } else {
            self.left.to_string()
        }
    }
}

/// Everything in hand and worn that wears out, in the order shown.
fn worn(host: &dyn ClientHost) -> Vec<(ItemStack, Wear)> {
    let Some(living) = host.local_player().and_then(|p| host.living(p.entity())) else {
        return Vec::new();
    };
    let held = [Hand::Main, Hand::Off].into_iter().filter_map(|hand| host.local_held_stack(hand));
    use EquipmentSlot::{Chest, Feet, Head, Legs};
    let armour = [Head, Chest, Legs, Feet].into_iter().filter_map(|s| living.equipment(host, s));
    held.chain(armour)
        .filter(|stack| ItemResource::of(stack).damageable(host))
        .filter_map(|stack| {
            let wear = Wear::new(stack.damage(), host.max_damage(stack.item())?)?;
            Some((stack, wear))
        })
        .collect()
}

pub fn widget(host: &dyn ClientHost) -> Widget {
    let percent = host.setting_bool(DURABILITY_PERCENT).unwrap_or(false);
    let time = host.client_session().client_level().and_then(|l| l.game_time(host)).unwrap_or(0);
    let row = |(stack, wear): (ItemStack, Wear)| Row {
        text: wear.text(percent),
        color: if wear.low() && time / 8 % 2 == 0 { 0xFFFF_FFFF } else { wear.color() },
        stack: Some(stack),
    };
    let rows = worn(host).into_iter().map(row).collect();
    Widget { element: Element::Durability, icon: None, rows, panel: false }
}

/// A row to show in the editor while nothing held or worn wears out.
pub fn example(host: &dyn ClientHost) -> Vec<Row> {
    let pickaxe = Identifier::parse("minecraft:iron_pickaxe").ok().and_then(|id| host.item_key(&id));
    let wear = Wear { left: 190, max: 250 };
    let percent = host.setting_bool(DURABILITY_PERCENT).unwrap_or(false);
    vec![Row { stack: pickaxe.map(ItemStack::of), text: wear.text(percent), color: wear.color() }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_uses_left_or_a_percent() {
        let wear = Wear::new(60, 250).unwrap();
        assert_eq!((wear.text(false).as_str(), wear.text(true).as_str()), ("190", "76%"));
        assert_eq!(Wear::new(249, 250).unwrap().text(true), "1%");
        assert_eq!(Wear::new(300, 250).unwrap().text(false), "0");
        assert_eq!(Wear::new(0, 0), None);
    }

    #[test]
    fn warns_when_nearly_broken_and_turns_from_green_to_red() {
        assert!(Wear::new(225, 250).unwrap().low() && !Wear::new(200, 250).unwrap().low());
        assert_eq!(Wear::new(0, 250).unwrap().color(), 0xFF55_FF55);
        assert_eq!(Wear::new(125, 250).unwrap().color(), 0xFFFF_FF55);
        assert_eq!(Wear::new(250, 250).unwrap().color(), 0xFFFF_5555);
    }
}
