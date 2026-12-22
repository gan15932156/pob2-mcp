//! Drives the real server over stdio. Needs Path of Building (PoE2) installed, or `POB2_PATH` set.

use std::path::Path;

use rmcp::{
    ServiceExt,
    model::CallToolRequestParams,
    service::{RoleClient, RunningService},
    transport::TokioChildProcess,
};
use serde_json::{Value, json};

struct Server(RunningService<RoleClient, ()>);

impl Server {
    async fn start(builds: &Path) -> Self {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_pob2-mcp"));
        command.env("POB2_BUILDS", builds);
        let transport = TokioChildProcess::new(command).expect("start the server");
        Self(().serve(transport).await.expect("MCP handshake"))
    }

    async fn try_call(&self, tool: &'static str, arguments: Value) -> Result<Value, String> {
        let request =
            CallToolRequestParams::new(tool).with_arguments(arguments.as_object().unwrap().clone());
        let result = self.0.call_tool(request).await.map_err(|e| e.to_string())?;
        let text = result.content[0].as_text().expect("text content").text.clone();
        if result.is_error == Some(true) {
            return Err(text);
        }
        Ok(serde_json::from_str(&text).expect("JSON result"))
    }

    async fn call(&self, tool: &'static str, arguments: Value) -> Value {
        self.try_call(tool, arguments).await.unwrap_or_else(|e| panic!("{tool}: {e}"))
    }

    async fn cold_resist(&self) -> f64 {
        self.call("get_stats", json!({})).await["stats"]["ColdResist"].as_f64().unwrap()
    }
}

const BELT: &str = "Rarity: RARE\nTest Cord\nHeavy Belt\n+30% to Cold Resistance";

#[tokio::test]
async fn edits_preview_undo_save_and_export() {
    let builds = tempfile::tempdir().unwrap();
    let server = Server::start(builds.path()).await;
    server.call("new_build", json!({"class": "Ranger", "ascendancy": "Deadeye", "level": 50})).await;
    let naked = server.cold_resist().await;

    let preview = server
        .call("equip_item", json!({"slot": "Belt", "text": BELT, "preview": true}))
        .await;
    assert_eq!(preview["stat_changes"]["ColdResist"], json!([naked as i64, naked as i64 + 30]));
    assert_eq!(server.cold_resist().await, naked, "a preview must not change the build");

    server.call("equip_item", json!({"slot": "Belt", "text": BELT})).await;
    assert_eq!(server.cold_resist().await, naked + 30.0);

    server
        .try_call("equip_item", json!({"slot": "Belt", "text": "Rarity: RARE\nX\nNo Such Base"}))
        .await
        .expect_err("an unknown base must be refused");
    assert_eq!(server.cold_resist().await, naked + 30.0, "a failed edit must be rolled back");

    server.call("undo", json!({})).await;
    assert_eq!(server.cold_resist().await, naked);

    server.call("equip_item", json!({"slot": "Belt", "text": BELT})).await;
    server.call("save_build", json!({"name": "round trip"})).await;
    server
        .try_call("save_build", json!({"name": "round trip"}))
        .await
        .expect_err("saving must not overwrite unless asked");
    let code = server.call("export_code", json!({})).await["code"].clone();

    for source in [json!({"name": "round trip"}), json!({"code": code})] {
        server.call("new_build", json!({"class": "Witch"})).await;
        assert_ne!(server.cold_resist().await, naked + 30.0);
        server.call("load_build", source).await;
        assert_eq!(server.cold_resist().await, naked + 30.0);
    }
}

#[tokio::test]
async fn quest_rewards_are_free_passives_with_choosable_options() {
    let builds = tempfile::tempdir().unwrap();
    let server = Server::start(builds.path()).await;
    server.call("new_build", json!({"class": "Ranger", "level": 50})).await;
    let fire = async || server.call("get_stats", json!({})).await["stats"]["FireResist"].as_f64().unwrap();
    let naked = fire().await;

    let taken = server
        .call("allocate_passives", json!({
            "nodes": ["Tattoo of Ngamahu", "Gemrot Skull"],
            "choices": {"Tattoo of Ngamahu": 2},
        }))
        .await;
    assert_eq!(taken["points_spent"], 0);
    assert_eq!(taken["points"]["used"], 0);
    assert_eq!(fire().await, naked + 5.0, "option 2 is the fire resistance one");

    server.call("save_build", json!({"name": "quests"})).await;
    server.call("new_build", json!({"class": "Witch"})).await;
    let build = server.call("load_build", json!({"name": "quests"})).await;
    assert_eq!(build["tree"]["quest_rewards"], json!(["Gemrot Skull", "Tattoo of Ngamahu: Fire Tattoo of Ngamahu"]));
    assert_eq!(fire().await, naked + 5.0);

    let found = server
        .call("search_passives", json!({"type": "QuestReward", "query": "tattoo", "allocated": true}))
        .await;
    assert_eq!(found["passives"][0]["name"], "Tattoo of Ngamahu");
    assert_eq!(found["passives"][0]["chosen"], 2);

    server.call("allocate_passives", json!({"nodes": ["Tattoo of Ngamahu"], "choices": {"Tattoo of Ngamahu": 1}})).await;
    assert_eq!(fire().await, naked, "choosing again swaps the option");
    server
        .try_call("allocate_passives", json!({"nodes": ["Gemrot Skull"], "choices": {"Gemrot Skull": 2}}))
        .await
        .expect_err("a passive without options cannot take a choice");

    server.call("deallocate_passives", json!({"nodes": ["Tattoo of Ngamahu"]})).await;
    let build = server.call("get_build", json!({})).await;
    assert_eq!(build["tree"]["quest_rewards"], json!(["Gemrot Skull"]));
}

#[tokio::test]
async fn stats_are_for_the_level_the_passive_points_give() {
    let builds = tempfile::tempdir().unwrap();
    let server = Server::start(builds.path()).await;
    server.call("new_build", json!({"class": "Witch"})).await;
    server.call("save_build", json!({"name": "auto level"})).await;
    // Saved at another level, as a build is after switching loadouts outside Path of Building.
    let path = builds.path().join("auto level.xml");
    let xml = std::fs::read_to_string(&path).unwrap();
    assert!(xml.contains(r#"characterLevelAutoMode="true""#), "a new build takes its level from its passive points");
    let stale = xml.replacen(r#" level="1""#, r#" level="90""#, 1);
    assert_ne!(stale, xml);
    std::fs::write(&path, stale).unwrap();
    let recalculated = async || server.call("set_character", json!({"preview": true})).await["stat_changes"].clone();

    let loaded = server.call("load_build", json!({"name": "auto level"})).await;
    assert_eq!(loaded["level"], 1);
    assert_eq!(recalculated().await, json!({}), "loading must report the stats of level 1, not 90");

    let notable = server.call("search_passives", json!({"type": "Notable", "limit": 1})).await["passives"][0]["id"].clone();
    let taken = server.call("allocate_passives", json!({"nodes": [notable]})).await;
    assert!(taken["points"]["used"].as_i64().unwrap() > 1, "the level must change");
    assert_eq!(recalculated().await, json!({}), "allocating must report the stats of the new level");
}

/// A small Build Planner file: passives and gems that come and go with level, and ids the game does not have.
const PLANNER: &str = r#"{
    "name": "Test planner",
    "ascendancy": "Ranger1",
    "passives": [
        {"id": "projectiles15", "level_interval": [2, 100]},
        {"id": "projectiles22", "level_interval": [10, 100]},
        {"id": "evasion11", "level_interval": [3, 9]},
        {"id": "no_such_passive"}
    ],
    "skills": [
        {"id": "Metadata/Items/Gems/SkillGemLightningArrow", "support_skills": [
            {"id": "Metadata/Items/Gems/SupportGemBrutality", "level_interval": [8, 100]}
        ]},
        {"id": "Metadata/Items/Gems/SkillGemNoSuchSkill"}
    ]
}"#;

#[tokio::test]
async fn a_build_planner_file_loads_as_it_stands_at_a_level() {
    let builds = tempfile::tempdir().unwrap();
    let file = builds.path().join("plan.build");
    std::fs::write(&file, PLANNER).unwrap();
    let file = file.to_str().unwrap();
    let server = Server::start(builds.path()).await;
    let allocated = async || {
        let found = server.call("search_passives", json!({"allocated": true})).await;
        let mut names: Vec<String> = found["passives"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().into()).collect();
        names.sort();
        names
    };
    let skill = |build: &Value| -> Vec<Value> {
        let group = build["skills"].as_array().unwrap().iter().find(|g| g["gems"][0]["name"] == "Lightning Arrow").expect("Lightning Arrow");
        group["gems"].as_array().unwrap().clone()
    };

    let last = server.call("load_build", json!({"planner": file})).await;
    assert_eq!((last["name"].as_str(), last["ascendancy"].as_str()), (Some("Test planner"), Some("Deadeye")));
    assert_eq!(allocated().await, ["Projectile Damage", "Projectile Damage"]);
    assert_eq!(skill(&last).iter().map(|g| g["name"].clone()).collect::<Vec<_>>(), ["Lightning Arrow", "Brutality I"]);
    assert_eq!(last["planner"]["unknown_passives"], json!(["no_such_passive"]));
    assert_eq!(last["planner"]["unknown_gems"], json!(["Metadata/Items/Gems/SkillGemNoSuchSkill"]));

    let early = server.call("load_build", json!({"planner": file, "level": 5})).await;
    assert_eq!(early["level"], 5);
    assert_eq!(allocated().await, ["Evasion", "Projectile Damage"]);
    let gems = skill(&early);
    assert_eq!(gems.len(), 1, "the support only comes at level 8");
    let usable = server.call("get_gem", json!({"name": "Lightning Arrow"})).await["usable_level"].clone();
    assert_eq!(gems[0]["level"], usable, "gems come at the highest level the character can use");

    server
        .try_call("load_build", json!({"code": "x", "level": 5}))
        .await
        .expect_err("level is only for planner files");
}

#[tokio::test]
async fn a_skill_group_can_be_kept_to_one_weapon_set() {
    let builds = tempfile::tempdir().unwrap();
    let server = Server::start(builds.path()).await;
    server.call("new_build", json!({"class": "Ranger", "level": 20})).await;
    server.call("equip_item", json!({"slot": "Weapon 1", "text": "Rarity: RARE\nPlain Bow\nCrude Bow"})).await;
    server
        .call("equip_item", json!({"slot": "Weapon 1 Swap", "text": "Rarity: RARE\nSharp Bow\nCrude Bow\n100% increased Physical Damage"}))
        .await;
    let made = server.call("set_skill_group", json!({"gems": [{"name": "Lightning Arrow"}], "main": true})).await;
    let group = made["group"]["group"].clone();
    assert!(made["group"]["weapon_sets"].is_null(), "a new group is used in every weapon set");

    let swapped = server.call("set_skill_group", json!({"group": group, "weapon_sets": [2]})).await;
    assert_eq!(swapped["group"]["weapon_sets"], json!([2]));
    let dps = swapped["stat_changes"]["TotalDPS"].as_array().expect("the bow in weapon set 2 changes the damage");
    assert!(dps[1].as_f64() > dps[0].as_f64());

    server
        .try_call("set_skill_group", json!({"group": group, "weapon_sets": [3]}))
        .await
        .expect_err("a third weapon set needs an ascendancy that grants it");
}

#[tokio::test]
async fn changing_supports_keeps_the_corruption_of_the_skill_gem() {
    let builds = tempfile::tempdir().unwrap();
    let server = Server::start(builds.path()).await;
    server.call("new_build", json!({"class": "Ranger", "level": 90})).await;
    server.call("set_skill_group", json!({"gems": [
        {"name": "Lightning Arrow", "level": 19, "quality": 20, "corrupted_level": 1},
    ]})).await;

    let changed = server
        .call("set_skill_group", json!({"group": 1, "gems": [
            {"name": "Lightning Arrow"},
            {"name": "Elemental Focus"},
        ]}))
        .await;

    let skill = &changed["group"]["gems"][0];
    assert_eq!(skill["level"], 19);
    assert_eq!(skill["quality"], 20);
    assert_eq!(skill["corrupted_level"], 1);
}

#[tokio::test]
async fn a_skill_granted_by_a_weapon_takes_supports_but_not_other_skills() {
    let builds = tempfile::tempdir().unwrap();
    let server = Server::start(builds.path()).await;
    server.call("new_build", json!({"class": "Witch", "level": 20})).await;
    server.call("equip_item", json!({"unique": "The Wicked Quill"})).await;
    let build = server.call("get_build", json!({})).await;
    let group = build["skills"].as_array().unwrap().iter().find(|g| g["granted_by"].is_string()).unwrap();
    let group = group["group"].as_i64().unwrap();
    server.call("set_main_skill", json!({"group": group})).await;

    let changed = server
        .call("set_skill_group", json!({"group": group, "gems": [{"name": "Controlled Destruction"}]}))
        .await;

    let names: Vec<_> = changed["group"]["gems"].as_array().unwrap().iter().map(|g| &g["name"]).collect();
    assert_eq!(names, ["Chaos Bolt", "Controlled Destruction"]);
    let dps = changed["stat_changes"]["TotalDPS"].as_array().expect("the support changes the damage");
    assert!(dps[1].as_f64() > dps[0].as_f64());

    let error = server
        .try_call("set_skill_group", json!({"group": group, "gems": [{"name": "Arc"}]}))
        .await
        .unwrap_err();
    assert!(error.contains("only take support gems"), "{error}");

    assert_eq!(changed["group"]["weapon_sets"], json!([1]), "the wand is in weapon set 1");
    let error = server
        .try_call("set_skill_group", json!({"group": group, "weapon_sets": [2]}))
        .await
        .unwrap_err();
    assert!(error.contains("used in that weapon's set"), "{error}");
}
