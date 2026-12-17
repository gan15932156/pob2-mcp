//! A small command-line MCP client that starts this program as a server and talks to it over stdio.

use std::io::BufRead;

use anyhow::{Context, Result, bail};
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, ContentBlock};
use rmcp::transport::TokioChildProcess;
use serde_json::{Map, Value};

/// Prints each tool's name and description.
pub async fn tools() -> Result<()> {
    let client = ().serve(connect()?).await?;
    for tool in client.list_all_tools().await? {
        println!("{}\n    {}", tool.name, tool.description.unwrap_or_default());
    }
    client.cancel().await?;
    Ok(())
}

/// Calls tools in order within one session and prints each result.
/// Takes one call from the arguments, or else one per line from stdin: `tool {"json": "arguments"}`.
pub async fn call(args: &[String]) -> Result<()> {
    let calls: Vec<String> = if args.is_empty() {
        std::io::stdin().lock().lines().collect::<std::io::Result<_>>()?
    } else {
        vec![args.join(" ")]
    };
    let client = ().serve(connect()?).await?;
    let mut failed = false;
    for line in calls.iter().map(|line| line.trim().trim_start_matches('\u{feff}')) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (tool, json) = line.split_once(char::is_whitespace).unwrap_or((line, "{}"));
        let arguments: Map<String, Value> = serde_json::from_str(json)
            .with_context(|| format!("the arguments of {tool} are not a JSON object"))?;
        let request = CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments);
        let result = client.call_tool(request).await?;
        failed |= result.is_error == Some(true);
        println!("## {tool}{}", if result.is_error == Some(true) { " (error)" } else { "" });
        for content in &result.content {
            if let ContentBlock::Text(text) = content {
                match serde_json::from_str::<Value>(&text.text) {
                    Ok(json) => println!("{}", serde_json::to_string_pretty(&json)?),
                    Err(_) => println!("{}", text.text),
                }
            }
        }
    }
    client.cancel().await?;
    if failed {
        bail!("at least one tool call failed");
    }
    Ok(())
}

fn connect() -> Result<TokioChildProcess> {
    let program = std::env::current_exe()?;
    Ok(TokioChildProcess::new(tokio::process::Command::new(program))?)
}
