//! Runs Path of Building on its own thread and answers commands one at a time.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value};
use tokio::sync::oneshot;

use crate::lua::Lua;

const BOOT: &str = include_str!("../lua/boot.lua");
const BRIDGE: &str = include_str!("../lua/bridge.lua");

/// PoB's calculations recurse deeply; its own launcher also reserves a large stack.
const STACK_SIZE: usize = 64 << 20;

struct Request {
    command: String,
    args: Value,
    reply: oneshot::Sender<Result<Value>>,
}

/// A handle to the one running Path of Building instance.
#[derive(Clone)]
pub struct Engine {
    requests: mpsc::Sender<Request>,
}

impl Engine {
    /// Starts Path of Building in the background. Commands sent before it is ready wait for it.
    pub fn start(install: Install) -> Result<Self> {
        // PoB opens its data files relative to the working directory.
        std::env::set_current_dir(&install.scripts)
            .with_context(|| format!("could not enter {}", install.scripts.display()))?;
        let (requests, inbox) = mpsc::channel();
        std::thread::Builder::new()
            .name("path-of-building".into())
            .stack_size(STACK_SIZE)
            .spawn(move || run(&install, inbox))?;
        Ok(Self { requests })
    }

    pub async fn call(&self, command: &str, args: Map<String, Value>) -> Result<Value> {
        let (reply, answer) = oneshot::channel();
        let request = Request {
            command: command.into(),
            args: Value::Object(args),
            reply,
        };
        let stopped = || anyhow!("Path of Building has stopped; restart this MCP server");
        self.requests.send(request).map_err(|_| stopped())?;
        answer.await.map_err(|_| stopped())?
    }
}

fn run(install: &Install, inbox: mpsc::Receiver<Request>) {
    let lua = boot(install);
    for Request { command, args, reply } in inbox {
        let result = match &lua {
            Ok(lua) => lua
                .call("__dispatch", &[&command, &args.to_string()])
                .and_then(|text| serde_json::from_str(&text).context("invalid reply from Lua")),
            Err(error) => Err(anyhow!("Path of Building could not start: {error:#}")),
        };
        // The client may have given up on this call; the next one still matters.
        let _ = reply.send(result);
    }
}

fn boot(install: &Install) -> Result<Lua> {
    let lua = Lua::new(&install.runtime)?;
    lua.exec(BOOT, "boot.lua")?;
    lua.exec(BRIDGE, "bridge.lua")?;
    Ok(lua)
}

/// Where Path of Building lives on disk.
pub struct Install {
    scripts: PathBuf,
    runtime: PathBuf,
}

impl Install {
    /// Uses the given folder, or else looks in the places the PoB installer uses.
    pub fn find(explicit: Option<&Path>) -> Result<Self> {
        if let Some(path) = explicit {
            return Self::at(path)
                .with_context(|| format!("no Path of Building (PoE2) in {}", path.display()));
        }
        ["APPDATA", "ProgramData", "ProgramFiles", "ProgramFiles(x86)"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|root| Path::new(&root).join("Path of Building Community (PoE2)"))
            .find_map(|path| Self::at(&path))
            .context(
                "Path of Building (PoE2) was not found. Install it from \
                 https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases, \
                 or set POB2_PATH to its folder or to a source checkout",
            )
    }

    /// Accepts an installed copy, a source checkout, or a checkout's `src` folder.
    fn at(path: &Path) -> Option<Self> {
        [path.to_path_buf(), path.join("src")]
            .into_iter()
            .filter(|scripts| scripts.join("Modules/Main.lua").is_file())
            .find_map(|scripts| {
                let runtime = [scripts.join("lua51.dll"), scripts.join("../runtime/lua51.dll")]
                    .into_iter()
                    .find(|dll| dll.is_file())?;
                Some(Self {
                    runtime: std::path::absolute(runtime).ok()?,
                    scripts: std::path::absolute(scripts).ok()?,
                })
            })
    }
}

/// The folder where the PoB app keeps its builds.
pub fn builds_folder() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("POB2_BUILDS") {
        return Ok(path.into());
    }
    let Some(documents) = dirs::document_dir() else {
        bail!("could not find the Documents folder; set POB2_BUILDS to the builds folder");
    };
    Ok(documents.join("Path of Building (PoE2)").join("Builds"))
}
