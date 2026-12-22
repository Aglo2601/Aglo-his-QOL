//! The player's own changes to what the veinminer breaks: blocks added to or removed from the
//! usual ores and logs, kept in `horizon-mod-data/pocketkit/veinminer_blocks.txt`.
use crate::{hud, settings, veinminer};
use mod_api::*;
use std::collections::BTreeMap;
use std::sync::{PoisonError, RwLock};

const FILE: &str = "veinminer_blocks.txt";

/// Blocks by `veinminer::family`: true when added, false when removed.
#[derive(Default, Debug, PartialEq)]
pub struct Changes(BTreeMap<String, bool>);

impl Changes {
    /// One block a line, `+` before an added one and `-` before a removed one.
    pub fn parse(text: &str) -> Self {
        let line = |line: &str| {
            let line = line.trim();
            let added = line.starts_with('+');
            let id = line.strip_prefix(['+', '-'])?.trim();
            (!id.is_empty()).then(|| (veinminer::family(id).to_owned(), added))
        };
        Self(text.lines().filter_map(line).collect())
    }

    pub fn write(&self) -> String {
        let line = |(id, added): (&String, &bool)| format!("{} {id}\n", if *added { '+' } else { '-' });
        self.0.iter().map(line).collect()
    }

    /// Whether the veinminer takes a block, `usual` being the answer without any change.
    pub fn takes(&self, id: &str, usual: bool) -> bool {
        self.0.get(veinminer::family(id)).copied().unwrap_or(usual)
    }

    /// Adds or removes a block. False when it already was that way.
    pub fn set(&mut self, id: &str, usual: bool, add: bool) -> bool {
        if self.takes(id, usual) == add {
            return false;
        }
        if usual == add {
            self.0.remove(veinminer::family(id));
        } else {
            self.0.insert(veinminer::family(id).to_owned(), add);
        }
        true
    }
}

/// The changes, shared by the key presses (client) and the mining (this game's own server).
#[derive(Default)]
pub struct VeinBlocks {
    /// None until read from the file.
    changes: RwLock<Option<Changes>>,
}

impl VeinBlocks {
    /// Reads the file once.
    pub fn load(&self, host: &dyn Host) {
        if self.changes.read().unwrap_or_else(PoisonError::into_inner).is_some() {
            return;
        }
        let bytes = path().and_then(|p| host.data_files().read(&p).ok()).unwrap_or_default();
        let changes = Changes::parse(&String::from_utf8_lossy(&bytes));
        *self.changes.write().unwrap_or_else(PoisonError::into_inner) = Some(changes);
    }

    pub fn takes(&self, id: &str, usual: bool) -> bool {
        let changes = self.changes.read().unwrap_or_else(PoisonError::into_inner);
        changes.as_ref().map_or(usual, |c| c.takes(id, usual))
    }

    /// Adds or removes the block under the crosshair, and says so in this player's chat only.
    pub fn change(&self, host: &mut dyn ClientHost, add: bool) {
        let Some((id, usual)) = looked_at(host) else {
            say(host, "look", "", "gray");
            return;
        };
        self.load(host);
        let (changed, text) = {
            let mut changes = self.changes.write().unwrap_or_else(PoisonError::into_inner);
            let changes = changes.get_or_insert_default();
            (changes.set(&id, usual, add), changes.write())
        };
        let name = settings::text(host, &hud::name_key("block", &id));
        if !changed {
            say(host, if add { "already" } else { "not_in" }, &name, "gray");
            return;
        }
        let saved = path().is_some_and(|p| host.data_files().write(&p, text.as_bytes()).is_ok());
        let (key, color) = if add { ("added", "green") } else { ("removed", "red") };
        say(host, key, &name, color);
        if !saved {
            say(host, "not_saved", "", "red");
        }
    }
}

fn path() -> Option<ConfigPath> {
    ConfigPath::new(FILE).ok()
}

/// The block under the crosshair, and whether the veinminer usually takes it.
fn looked_at(host: &dyn ClientHost) -> Option<(String, bool)> {
    let Some(CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else {
        return None;
    };
    let level = host.client_session().client_level()?;
    let block = level.block(host, [pos.x, pos.y, pos.z])?;
    let id = block.id(host);
    let any = host.setting_choice(settings::VEIN_BLOCKS) == Some(1);
    let usual = any || veinminer::is_usual(host, block, &id);
    Some((id, usual))
}

/// A line in this player's chat. Nothing is sent to the server or other players.
fn say(host: &mut dyn ClientHost, key: &str, name: &str, color: &str) {
    let line = settings::text_with(host, &format!("pocketkit.veinminer.{key}"), &[name]);
    let mut line = Text::literal(line);
    line.style.color = Some(color.into());
    let _ = host.chat_line(line);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_added_and_removed_once() {
        let mut changes = Changes::default();
        assert!(changes.set("minecraft:glowstone", false, true));
        assert!(!changes.set("minecraft:glowstone", false, true));
        assert!(changes.takes("minecraft:glowstone", false));
        assert!(changes.set("minecraft:glowstone", false, false));
        assert!(!changes.takes("minecraft:glowstone", false));
        // An ore can be taken out, its deepslate kind with it, and put back.
        assert!(changes.set("minecraft:coal_ore", true, false));
        assert!(!changes.takes("minecraft:deepslate_coal_ore", true));
        assert!(changes.takes("minecraft:iron_ore", true));
        assert!(changes.set("minecraft:deepslate_coal_ore", true, true));
        assert_eq!(changes, Changes::default());
    }

    #[test]
    fn the_file_reads_back_as_written() {
        let mut changes = Changes::default();
        changes.set("minecraft:glowstone", false, true);
        changes.set("minecraft:coal_ore", true, false);
        changes.set("other:marble", false, true);
        assert_eq!(changes.write(), "- coal_ore\n+ glowstone\n+ other:marble\n");
        assert_eq!(Changes::parse(&changes.write()), changes);
        assert_eq!(Changes::parse("\nnonsense\n+\n"), Changes::default());
    }
}
