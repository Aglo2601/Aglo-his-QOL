//! Sneak while mining: the whole vein (or tree trunk) breaks, as the player's own breaks,
//! so drops, enchantments, experience and tool wear stay the game's.
use crate::vein_blocks::VeinBlocks;
use crate::settings::{self, VEIN, VEIN_BLOCKS, VEIN_LIMIT, VEIN_LIMIT_DEFAULT};
use mod_api::*;
use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;

/// The vein being broken: its breaker, blocks and the drops gathered so far.
#[derive(Default)]
struct Run {
    breaker: u128,
    blocks: HashSet<[i32; 3]>,
    drops: Vec<ItemStack>,
    experience: u32,
}

#[derive(Default)]
pub struct VeinMiner {
    pub blocks: VeinBlocks,
    run: Mutex<Option<Run>>,
}

/// Blocks that count as one vein: deepslate ores join their stone kind.
pub fn family(id: &str) -> &str {
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    path.strip_prefix("deepslate_")
        .filter(|rest| rest.ends_with("_ore"))
        .unwrap_or(path)
}

pub fn is_ore(id: &str) -> bool {
    id.ends_with("_ore") || id == "minecraft:ancient_debris"
}

/// Whether the veinminer takes a block when the player changed nothing: ores and logs.
pub fn is_usual(host: &dyn Host, block: BlockKey, id: &str) -> bool {
    is_ore(id) || host.block_in_tag(block, "minecraft:logs") == Some(true)
}

/// The blocks connected to `origin` (diagonals too) that `same` accepts, nearest first.
pub fn find_vein(
    origin: [i32; 3],
    limit: usize,
    mut same: impl FnMut([i32; 3]) -> bool,
) -> Vec<[i32; 3]> {
    let mut found = vec![origin];
    let mut seen = HashSet::from([origin]);
    let mut queue = VecDeque::from([origin]);
    while let Some([x, y, z]) = queue.pop_front() {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if found.len() >= limit {
                        return found;
                    }
                    let pos = [x + dx, y + dy, z + dz];
                    if seen.insert(pos) && same(pos) {
                        found.push(pos);
                        queue.push_back(pos);
                    }
                }
            }
        }
    }
    found
}

impl VeinMiner {
    pub fn break_block(&self, host: &mut dyn ServerHost, event: &BreakBlockEvent<'_>) -> Flow {
        if self.run.lock().unwrap().is_some() || settings::server_value(host, VEIN).as_deref() == Some("false") {
            return Flow::Continue;
        }
        let origin = event.pos;
        let Some(player) = host.players().acting_player() else {
            return Flow::Continue;
        };
        if player.entity().is_shift_key_down(host) != Some(true) || player.is_creative(host) == Some(true) {
            return Flow::Continue;
        }
        let Some(level) = player.level(host) else {
            return Flow::Continue;
        };
        let Some(key) = level.block(host, origin) else {
            return Flow::Continue;
        };
        let id = key.id(host);
        let any = matches!(
            settings::server_value(host, VEIN_BLOCKS).as_deref(),
            Some("1" | "any_block" | "pocketkit.option.any_block")
        );
        self.blocks.load(host);
        if !self.blocks.takes(&id, any || is_usual(host, key, &id)) {
            return Flow::Continue;
        }
        // Without the right tool the blocks would break for nothing.
        if player.has_correct_tool_for_drops(host, event.state) != Some(true) {
            return Flow::Continue;
        }
        let limit = settings::server_value(host, VEIN_LIMIT)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(VEIN_LIMIT_DEFAULT)
            .clamp(1.0, 256.0) as usize;
        let vein = find_vein(origin, limit, |pos| {
            level
                .block(host, pos)
                .is_some_and(|other| family(&other.id(host)) == family(&id))
        });
        if vein.len() < 2 {
            return Flow::Continue;
        }
        let tool = held(host, player);
        *self.run.lock().unwrap() = Some(Run {
            breaker: player.uuid(),
            blocks: vein.iter().copied().collect(),
            ..Run::default()
        });
        let mut origin_broken = false;
        for &pos in &vein {
            // Stop once the tool breaks, so no ore is lost to a bare hand.
            if held(host, player) != tool {
                break;
            }
            let broken = player.destroy_block(host, pos, false);
            origin_broken |= broken && pos == origin;
        }
        let run = self.run.lock().unwrap().take().unwrap_or_default();
        for stack in merge(run.drops, |s| host.max_stack_size(s.item()).unwrap_or(64)) {
            let _ = level.pop_resource(host, origin, stack);
        }
        if run.experience > 0 {
            let [x, y, z] = origin.map(|v| f64::from(v) + 0.5);
            level.award_experience(host, x, y, z, run.experience);
        }
        // The loop already broke the block the player mined.
        if origin_broken { Flow::Cancel } else { Flow::Continue }
    }

    /// Takes the vein's drops, to set them down together at the mined block.
    pub fn block_drops(&self, event: &mut BlockDropsEvent<'_>) {
        let mut run = self.run.lock().unwrap();
        let Some(run) = run.as_mut() else { return };
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        if event.breaker == Some(run.breaker) && run.blocks.contains(&pos) {
            run.drops.extend(event.drops.drain(..).map(|d| d.stack));
            run.experience += std::mem::take(&mut event.experience);
        }
    }
}

/// The item in the player's main hand.
fn held(host: &dyn ServerHost, player: PlayerRef) -> Option<ItemKey> {
    host.living(player.entity())?.hand_item(host, Hand::Main).map(|s| s.item())
}

/// Folds equal stacks together, up to each item's stack size.
fn merge(stacks: Vec<ItemStack>, max: impl Fn(&ItemStack) -> u32) -> Vec<ItemStack> {
    let mut merged: Vec<ItemStack> = Vec::new();
    for mut stack in stacks {
        let limit = max(&stack);
        let mut rest = stack.count();
        for into in merged.iter_mut().filter(|m| m.is_stackable_with(&stack)) {
            let room = limit.saturating_sub(into.count()).min(rest);
            if room > 0 && into.grow(room).is_ok() {
                rest -= room;
            }
        }
        if rest > 0 && stack.set_count(rest).is_ok() {
            merged.push(stack);
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vein_includes_diagonals_and_stops_at_the_limit() {
        let ore: HashSet<[i32; 3]> = [[0, 0, 0], [1, 1, 1], [2, 1, 1], [9, 9, 9]].into();
        let vein = find_vein([0, 0, 0], 64, |p| ore.contains(&p));
        assert_eq!(vein, [[0, 0, 0], [1, 1, 1], [2, 1, 1]]);
        assert_eq!(find_vein([0, 0, 0], 10, |_| true).len(), 10);
        assert_eq!(find_vein([0, 0, 0], 64, |_| false), [[0, 0, 0]]);
    }

    #[test]
    fn deepslate_ore_joins_its_stone_kind() {
        assert_eq!(family("minecraft:deepslate_iron_ore"), family("minecraft:iron_ore"));
        assert_ne!(family("minecraft:gold_ore"), family("minecraft:iron_ore"));
        assert_eq!(family("minecraft:deepslate_bricks"), "deepslate_bricks");
        assert!(is_ore("minecraft:nether_quartz_ore") && is_ore("minecraft:ancient_debris"));
        assert!(!is_ore("minecraft:stone"));
    }
}
