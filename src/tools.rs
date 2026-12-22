//! The tool list offered to MCP clients.
//!
//! Each tool is carried out by the function of the same name in `lua/bridge.lua`, except the few
//! that touch files or the network, which `server.rs` handles.

use std::sync::{Arc, LazyLock};

use rmcp::model::{Tool, ToolAnnotations};
use serde_json::{Map, Value, json};

enum Effect {
    /// Only reads the build.
    Read,
    /// Changes the build in memory; `undo` reverses it.
    Edit,
    /// Replaces the build in memory, which `undo` cannot reverse.
    Open,
    /// Writes to the user's build folder.
    Save,
}
use Effect::*;

pub static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(all);

fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn choice(description: &str, options: &[&str]) -> Value {
    json!({ "type": "string", "description": description, "enum": options })
}

fn int(description: &str, min: i64, max: i64) -> Value {
    json!({ "type": "integer", "description": description, "minimum": min, "maximum": max })
}

fn flag(description: &str) -> Value {
    json!({ "type": "boolean", "description": description })
}

fn tool(
    name: &'static str,
    effect: Effect,
    description: &'static str,
    required: &[&str],
    properties: Value,
) -> Tool {
    let annotations = match effect {
        Read => ToolAnnotations::new().read_only(true),
        Edit => ToolAnnotations::new().read_only(false).destructive(false),
        Open | Save => ToolAnnotations::new().read_only(false).destructive(true),
    };
    let schema = json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    });
    let Value::Object(schema) = schema else {
        unreachable!("the schema literal is an object")
    };
    Tool::new(name, description, Arc::<Map<String, Value>>::new(schema)).with_annotations(annotations)
}

#[rustfmt::skip]
fn all() -> Vec<Tool> {
    let limit = int("Maximum results.", 1, 200);
    let preview = flag("Report the effect without keeping the change.");
    let stat = text("Stat to rank by, such as FullDPS, CombinedDPS, TotalDPS, AverageDamage, Speed, Life, EnergyShield, Armour, Evasion, Mana, Spirit, TotalEHP, SecondMinimalMaximumHitTaken, FireMaximumHitTaken, CritChance, EffectiveMovementSpeedMod or MinionLife. An unknown name returns the full list.");
    let nodes = json!({ "type": "array", "minItems": 1, "items": { "type": ["string", "integer"] }, "description": "Passive names or ids. Use ids when several passives share a name." });
    let gem = json!({
        "type": "object",
        "properties": {
            "name": text("Exact gem name."),
            "level": int("Defaults to the highest the character can use.", 1, 40),
            "quality": int("Default 0.", 0, 40),
            "corrupted_level": int("For a corrupted gem: the levels corruption added or removed.", -1, 1),
            "enabled": flag("Default true."),
            "count": int("Number of copies.", 1, 100),
        },
        "required": ["name"],
        "additionalProperties": false,
    });

    vec![
        tool("list_builds", Read, "List the user's saved Path of Building (PoE2) builds.", &[], json!({
            "query": text("Only builds whose name contains this."),
        })),
        tool("load_build", Open, "Open a build and make it current. Give exactly one source. Replaces the current build, so save that first if it has unsaved work.", &[], json!({
            "name": text("Saved build name from list_builds."),
            "code": text("A Path of Building export code."),
            "url": text("A share link from pobb.in, maxroll.gg, poe.ninja, pob.codes, poe2db.tw, pastebin.com or rentry.co."),
            "planner": text("A Path of Exile 2 Build Planner (.build) file: its name in the game's BuildPlanner folder, or its full path. Brings in passives and gems, not gear; reports ids Path of Building does not know."),
            "level": int("For a planner: take the passives and gems it has at this character level. Default: its final state.", 1, 100),
        })),
        tool("new_build", Open, "Start an empty build and make it current. Replaces the current build, so save that first if it has unsaved work.", &["class"], json!({
            "class": text("Class name. An unknown name returns the valid list."),
            "ascendancy": text("Ascendancy name. An unknown name returns the valid list."),
            "level": int("Character level.", 1, 100),
            "name": text("Build name."),
        })),
        tool("save_build", Save, "Save the current build into the user's Path of Building folder, where the app can open it. Never replaces an existing file unless overwrite is true.", &[], json!({
            "name": text("File name without extension. Defaults to the build's name."),
            "overwrite": flag("Replace an existing build of that name. The old file is kept beside it as .xml.bak."),
        })),
        tool("export_code", Read, "Get the current build as a code to paste into Path of Building's Import tab.", &[], json!({})),
        tool("get_build", Read, "Summarise the current build: class, level, points, skill groups, items, notables, main stats and warnings.", &[], json!({})),
        tool("set_character", Edit, "Change the class, ascendancy or level. Changing class drops passives that no longer connect.", &[], json!({
            "class": text("Class name."),
            "ascendancy": text("Ascendancy name, or None."),
            "level": int("Character level.", 1, 100),
            "preview": preview,
        })),
        tool("undo", Edit, "Undo the most recent changes to the current build.", &[], json!({
            "steps": int("How many changes to undo. Default 1.", 1, 50),
        })),
        tool("get_stats", Read, "Read calculated stats. Without a query, returns what Path of Building's sidebar shows. With one, searches every output value by name.", &[], json!({
            "query": text("Words that must all appear in the stat name, for example 'fire resist'."),
        })),
        tool("explain_stat", Read, "Show how a stat is calculated and which passives, items and gems modify it.", &["stat"], json!({
            "stat": text("Exact stat or modifier name, for example Life, Speed, CritChance, FireResist or PhysicalDamage."),
        })),
        tool("search_passives", Read, "Search the passive tree by name or effect, nearest first. Distance is the number of points needed to reach a passive.", &[], json!({
            "query": text("Words that must all appear in the name or effects, for example 'critical bow'."),
            "type": choice("Only this type.", &["Notable", "Keystone", "Normal", "Socket", "Attribute", "Ascendancy", "QuestReward"]),
            "ascendancy": text("Search this ascendancy's passives instead, for example to compare before choosing one."),
            "max_distance": int("Only passives within this many points.", 0, 200),
            "allocated": flag("Only allocated (true) or only unallocated (false) passives."),
            "limit": limit,
        })),
        tool("rank_passives", Read, "Calculate which reachable passives improve a stat most per point, counting the path to them. With allocated true, shows what each allocated passive contributes, as the change from removing it. Quest rewards cost no points and are not ranked. Larger distances take longer.", &["stat"], json!({
            "stat": stat,
            "max_distance": int("Furthest passive to consider, in points. Default 6.", 1, 30),
            "allocated": flag("Rank allocated passives instead."),
            "limit": limit,
        })),
        tool("allocate_passives", Edit, "Allocate passives and the shortest path to each, in order. Also changes the attribute or chosen option of passives already allocated. Quest rewards cost no points.", &["nodes"], json!({
            "nodes": nodes,
            "choices": {
                "type": "object",
                "description": "For passives with options: maps the name or id, written as in nodes, to the option number from search_passives. Default 1.",
                "additionalProperties": { "type": "integer", "minimum": 1 },
            },
            "attribute": choice("Attribute for the attribute passives on the path. Default Strength.", &["Strength", "Dexterity", "Intelligence"]),
            "weapon_set": int("Allocate for this weapon set only. A third set needs an ascendancy that grants it.", 1, 3),
            "preview": preview,
        })),
        tool("deallocate_passives", Edit, "Refund passives and everything that depends on them.", &[], json!({
            "nodes": nodes,
            "all": flag("Refund the whole tree."),
            "preview": preview,
        })),
        tool("search_gems", Read, "Search skill and support gems by name, tags, weapon or description.", &[], json!({
            "query": text("Words that must all appear, for example 'bow lightning'."),
            "kind": choice("Only this kind.", &["active", "support"]),
            "supports_group": int("Only supports that work with this skill group.", 1, 100),
            "limit": limit,
        })),
        tool("get_gem", Read, "Get a gem's full effects at a level.", &["name"], json!({
            "name": text("Exact gem name."),
            "level": int("Gem level. Defaults to the highest the character can use.", 1, 40),
            "quality": int("Gem quality. Default 0.", 0, 40),
        })),
        tool("set_skill_group", Edit, "Create a skill group, or change one. Giving gems replaces all gems in the group; a gem that was already there keeps any value you leave out. A skill granted by an item or passive stays in its group, so give only its supports.", &[], json!({
            "group": int("Group to change. Omit to create one.", 1, 100),
            "gems": { "type": "array", "minItems": 1, "items": gem, "description": "The active skill and its supports." },
            "label": text("Label."),
            "enabled": flag("Whether the group is active."),
            "include_in_full_dps": flag("Count this group in FullDPS."),
            "weapon_sets": {
                "type": "array", "minItems": 1, "items": { "type": "integer", "minimum": 1, "maximum": 3 },
                "description": "Weapon sets the group is used in, such as [2] for a skill used from weapon swap. Its stats then use that set's weapons and passives. Default all. A skill granted by a weapon always uses that weapon's set.",
            },
            "main": flag("Make this the main skill group."),
            "preview": preview,
        })),
        tool("remove_skill_group", Edit, "Delete a skill group.", &["group"], json!({
            "group": int("Group number from get_build.", 1, 100),
            "preview": preview,
        })),
        tool("set_main_skill", Edit, "Choose which skill the DPS stats describe. Returns the parts and stat sets the skill offers.", &["group"], json!({
            "group": int("Group number from get_build.", 1, 100),
            "active_skill": int("Which active skill in the group.", 1, 50),
            "part": int("Which part of the skill.", 1, 50),
            "stat_set": int("Which stat set, such as projectile or explosion.", 1, 50),
            "stages": int("Stage count.", 0, 1000),
            "preview": preview,
        })),
        tool("rank_supports", Read, "Try every compatible support gem in a skill group and rank them by a stat. Defaults to the main skill's DPS.", &[], json!({
            "group": int("Group number. Defaults to the main group.", 1, 100),
            "stat": stat,
            "replace": text("Name of a gem in the group to swap out, instead of adding one."),
            "limit": limit,
        })),
        tool("search_items", Read, "Search unique items or base types.", &["kind"], json!({
            "kind": choice("What to search.", &["unique", "base"]),
            "query": text("Words that must all appear in the name or modifiers."),
            "type": text("Item type, for example Bow, Body Armour, Ring, Jewel or Charm."),
            "max_level": int("Highest level requirement.", 0, 100),
            "limit": limit,
        })),
        tool("search_affixes", Read, "List the prefixes and suffixes that can roll on a base type, with the best tier of each. Use it to write realistic rare items.", &["base"], json!({
            "base": text("Exact base type name."),
            "query": text("Words that must all appear in the affix."),
            "item_level": int("Only affixes available at this item level.", 1, 100),
            "limit": limit,
        })),
        tool("rank_uniques", Read, "Try every unique that fits a slot at the character's level and rank them by a stat.", &["slot", "stat"], json!({
            "slot": text("Slot name, for example Weapon 1, Body Armour or Ring 1."),
            "stat": stat,
            "limit": limit,
        })),
        tool("get_item", Read, "Get an item's full text, ready to edit and equip.", &[], json!({
            "slot": text("Slot name."),
            "unique": text("Or a unique item's name."),
        })),
        tool("equip_item", Edit, "Equip an item. Use preview to compare it with the current one.", &[], json!({
            "text": text("Item text, one property per line: 'Rarity: RARE', a name, the base type, optionally 'Quality: 20', 'Sockets: S S', 'Rune: <name>' and 'Implicits: <count>' followed by the implicits, then one modifier per line with final values."),
            "unique": text("Or a unique item's name, equipped with average rolls."),
            "slot": text("Slot name. Defaults to the first free slot that fits. Jewels use 'Jewel <passive id>'."),
            "active": flag("For flasks and charms: whether it is in use. Default true."),
            "preview": preview,
        })),
        tool("unequip_item", Edit, "Empty a slot.", &["slot"], json!({
            "slot": text("Slot name."),
            "preview": preview,
        })),
        tool("search_config", Read, "Search configuration options such as enemy type, charges and conditions. Without a query, lists the options that are set.", &[], json!({
            "query": text("Words that must all appear in the option's name or label."),
            "relevant_only": flag("Also list every option Path of Building considers relevant to this build."),
            "limit": limit,
        })),
        tool("set_config", Edit, "Set configuration options, or add custom modifiers.", &[], json!({
            "values": {
                "type": "object",
                "description": "Option names from search_config mapped to new values. null resets an option.",
                "additionalProperties": { "type": ["string", "number", "boolean", "null"] },
            },
            "custom_modifiers": text("Modifier lines applied to the character, one per line. Replaces existing ones."),
            "preview": preview,
        })),
    ]
}
