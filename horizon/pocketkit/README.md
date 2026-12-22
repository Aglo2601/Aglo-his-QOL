# PocketKit for Horizon

One mod, twelve features, each with its own switch in **Options > Mods > PocketKit > Config**.
Text follows the game's language (English, or French for `fr_fr` and `fr_ca`).

| Feature | How to use it |
| --- | --- |
| Minimap | Top-right corner; position, size, zoom, rotation and shape are in Config |
| Automatic map | Fills in as you explore and is saved per world. **M** opens it: drag, scroll to zoom |
| Coordinates | Top of the screen, with the direction you face. **H** shows or hides them |
| Durability | Uses left on your held items and armor. Blinks at 10% or less |
| Zoom | Hold **Z**; the mouse wheel zooms further in or out |
| Sprint toggle | **V** |
| Veinminer | Sneak while mining ore or logs with the right tool (64 blocks by default). Two keys, unbound until you set them in Controls, add or remove the block you look at |
| Block info (WAILA) | Look at a block or creature |
| Recipe viewer (JEI) | Item list beside every inventory, creative included. Click an item or press **R** for recipes; right-click or **U** for uses; **+** fills the grid. The search ignores capitals and accents; `@name` searches by mod |
| Scroll items | Wheel over a slot moves items one at a time: up sends them to the hotbar or chest. **Reverse scrolling** in Config flips it |
| Inventory sorting | Small button on inventories and chests, or middle-click |
| Enchantment descriptions | In item tooltips |

Everything on screen can be moved or switched off: coordinates, block info, durability and the sprint
indicator have eight positions each under **On-screen display** in Config, and the minimap has the four corners.

### HUD editor

Pause the game and click **PocketKit: edit HUD** in the top left (or bind **Edit HUD** in Controls). Drag anything
where you want it, right-click to turn it on or off, **R** to reset the positions, **Esc** when done. The minimap
snaps to the nearest corner. Picking a position in Config replaces a dragged one.

## Install

1. Install Minecraft: Java Edition with the official launcher and play 26.3 once.
2. In the Horizon launcher, open your instance's ⋮ menu > **Open folder**.
3. Put `pocketkit.hmod` in a folder there named `horizon-native-mods` (create it if needed).
4. Add the line `mod.pocketkit:true` to `horizon-mods.txt` in the same place (create it if needed).
5. On the launcher's **Mods** page choose **Build**, accept the native code notice, then play.

## Installation (français)

1. Installez Minecraft: Java Edition avec le lanceur officiel et lancez la 26.3 une fois.
2. Dans le lanceur Horizon, menu ⋮ de votre instance > ouvrir le dossier.
3. Placez `pocketkit.hmod` dans un dossier nommé `horizon-native-mods` (à créer si besoin).
4. Ajoutez la ligne `mod.pocketkit:true` au fichier `horizon-mods.txt` au même endroit (à créer si besoin).
5. Sur la page Mods du lanceur, lancez la compilation, acceptez l'avis de code natif, puis jouez.

## Shaders

Horizon has shaders built in: **Options > Video Settings > Shaders > Shader Packs**. **K** turns the
picked pack on or off.

## Limits

- Veinminer needs the mod on the server, so it works in single player and worlds you host, not on ordinary servers.
- Blocks you add to the veinminer apply in single player and worlds you host. A dedicated server uses its own list.
- The automatic map does not cover the Nether (its surface is the bedrock roof). The minimap does.

Sorting and scrolling are adapted from Horizon's own inventory mod. License: LGPL-3.0-or-later.
