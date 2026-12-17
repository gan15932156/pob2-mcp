mod builds;
mod client;
mod engine;
mod lua;
mod server;
mod tools;

use std::path::PathBuf;

use anyhow::{Result, bail};
use rmcp::ServiceExt;
use rmcp::transport::stdio;

const USAGE: &str = "\
pob2-mcp: an MCP server for Path of Building (PoE2)

  pob2-mcp                       serve MCP over stdio (what an MCP client runs)
  pob2-mcp tools                 list the tools
  pob2-mcp call <tool> [json]    call one tool
  pob2-mcp call                  call several in one session, one '<tool> <json>' per line of stdin

Environment:
  POB2_PATH     Path of Building folder, if it is not in the default install location
  POB2_BUILDS   builds folder, if it is not in Documents
  POB2_LOG      set to 1 to print Path of Building's own log to stderr";

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => serve().await,
        Some("tools") => client::tools().await,
        Some("call") => client::call(&args[1..]).await,
        Some("help" | "-h" | "--help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => bail!("unknown command '{other}'\n\n{USAGE}"),
    }
}

async fn serve() -> Result<()> {
    let install = engine::Install::find(std::env::var_os("POB2_PATH").map(PathBuf::from).as_deref())?;
    let library = builds::Library::new(std::path::absolute(engine::builds_folder()?)?);
    let engine = engine::Engine::start(install)?;
    server::Server::new(engine, library).serve(stdio()).await?.waiting().await?;
    // The engine thread may be mid-calculation; nothing it holds needs saving.
    std::process::exit(0)
}
