//! The MCP server: routes each tool call to the engine, or to the build folder.

use std::sync::Arc;

use anyhow::{Result, bail};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Map, Value, json};

use crate::builds::{self, Library};
use crate::engine::Engine;
use crate::tools::TOOLS;

const INSTRUCTIONS: &str = "\
Plans Path of Exile 2 builds with the real Path of Building engine. One build is open at a time; \
every edit returns how the stats changed, can be tried with preview, and can be undone.

Your own knowledge of the game may be out of date. Look up gems, passives, items and ascendancies \
here before naming them, and take every number from a tool result.

To make a build: new_build, then set_skill_group with main set, set_config for the enemy and \
conditions, equip_item for gear, and allocate_passives. Use rank_passives, rank_supports and \
rank_uniques to choose between options, and check points and warnings in get_build. A new build has no \
quest rewards (Spirit, Life, resistances): they are free passives, so allocate the ones the character has \
done, found with search_passives type QuestReward. Keep rare items \
realistic with search_affixes, and only turn on conditions the build can really keep up. Compare ManaPerSecondCost with \
ManaRegenRecovery: nothing warns about a skill that runs out of mana. \
Give skills used from weapon swap their weapon_sets; Spirit is only charged while weapon set 1 is \
calculated, so check it with a set 1 skill as the main skill. \
Finish with save_build or export_code.";

#[derive(Clone)]
pub struct Server {
    engine: Engine,
    library: Arc<Library>,
}

type Args = Map<String, Value>;

impl Server {
    pub fn new(engine: Engine, library: Library) -> Self {
        Self { engine, library: Arc::new(library) }
    }

    async fn run(&self, tool: &str, args: Args) -> Result<Value> {
        match tool {
            "list_builds" => self.list_builds(&args),
            "load_build" => self.load_build(&args).await,
            "save_build" => self.save_build(&args).await,
            "export_code" => {
                let (_, xml) = self.current_xml().await?;
                Ok(json!({ "code": builds::encode(&xml)? }))
            }
            _ => self.engine.call(tool, args).await,
        }
    }

    fn list_builds(&self, args: &Args) -> Result<Value> {
        let query = text(args, "query").unwrap_or_default().to_lowercase();
        let mut names = self.library.list()?;
        names.retain(|name| name.to_lowercase().contains(&query));
        Ok(json!({ "builds": names }))
    }

    async fn load_build(&self, args: &Args) -> Result<Value> {
        let level = args.get("level").filter(|level| !level.is_null());
        let sources = (text(args, "name"), text(args, "code"), text(args, "url"), text(args, "planner"));
        if let (None, None, None, Some(planner)) = sources {
            let (name, text) = builds::read_planner(planner)?;
            let mut call = Map::from_iter([("name".into(), name.into()), ("text".into(), text.into())]);
            if let Some(level) = level {
                call.insert("level".into(), level.clone());
            }
            return self.engine.call("load_planner", call).await;
        }
        if level.is_some() {
            bail!("level only applies to a planner file");
        }
        let (name, xml) = match sources {
            (Some(name), None, None, None) => (name.to_owned(), self.library.read(name)?),
            (None, Some(code), None, None) => ("Imported build".into(), builds::decode(code)?),
            (None, None, Some(url), None) => {
                let url = url.to_owned();
                let xml = tokio::task::spawn_blocking(move || builds::download(&url)).await??;
                ("Imported build".into(), xml)
            }
            _ => bail!("give exactly one of name, code, url or planner"),
        };
        builds::check(&xml)?;
        let args = Map::from_iter([("name".into(), name.into()), ("xml".into(), xml.into())]);
        self.engine.call("load_xml", args).await
    }

    async fn save_build(&self, args: &Args) -> Result<Value> {
        let (current, xml) = self.current_xml().await?;
        let name = text(args, "name").unwrap_or(&current);
        let overwrite = args.get("overwrite").and_then(Value::as_bool).unwrap_or(false);
        let path = self.library.write(name, &xml, overwrite)?;
        Ok(json!({ "saved": name, "path": path }))
    }

    async fn current_xml(&self) -> Result<(String, String)> {
        let saved = self.engine.call("save_xml", Map::new()).await?;
        match (saved["name"].as_str(), saved["xml"].as_str()) {
            (Some(name), Some(xml)) => Ok((name.into(), xml.into())),
            _ => bail!("Path of Building could not write the build"),
        }
    }
}

fn text<'a>(args: &'a Args, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(TOOLS.clone()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Some(tool) = TOOLS.iter().find(|tool| tool.name == request.name) else {
            return Err(ErrorData::invalid_params(format!("unknown tool '{}'", request.name), None));
        };
        let args = request.arguments.unwrap_or_default();
        let result = match check_args(&tool.input_schema, &args) {
            Ok(()) => self.run(&tool.name, args).await,
            Err(error) => Err(error),
        };
        Ok(match result {
            Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(format!("{error:#}"))]),
        }
        .into())
    }
}

/// Checks the top-level arguments against the tool's schema, so mistakes are named instead of ignored.
fn check_args(schema: &Args, args: &Args) -> Result<()> {
    let properties = schema["properties"].as_object().expect("every tool lists its properties");
    for name in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if args.get(name).is_none_or(Value::is_null) {
            bail!("'{name}' is required");
        }
    }
    for (name, value) in args.iter().filter(|(_, value)| !value.is_null()) {
        let Some(property) = properties.get(name) else {
            let known: Vec<_> = properties.keys().map(String::as_str).collect();
            bail!("unknown argument '{name}'. This tool takes: {}", known.join(", "));
        };
        let expected = property["type"].as_str().unwrap_or_default();
        let fits = match expected {
            "string" => value.is_string(),
            "integer" => value.as_i64().is_some_and(|n| {
                property["minimum"].as_i64().is_none_or(|min| n >= min)
                    && property["maximum"].as_i64().is_none_or(|max| n <= max)
            }),
            "boolean" => value.is_boolean(),
            "array" => value.as_array().is_some_and(|items| !items.is_empty()),
            "object" => value.is_object(),
            _ => true,
        };
        let allowed = property["enum"].as_array().is_none_or(|options| options.contains(value));
        if !fits || !allowed {
            bail!("'{name}' does not fit its schema: {property}");
        }
    }
    Ok(())
}
