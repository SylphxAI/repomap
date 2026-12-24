use crate::Args;
use anyhow::{bail, Result};
use repomap_core::graph::oracle::Oracle;
use serde_json::json;
use std::io::{self, BufRead, Write};

pub(super) fn run(cmd: &str, args: &Args) -> Result<()> {
    if cmd != "impact" || args.flag("oracle") != Some("true") {
        bail!("--oracle, --sites and --batch require repomap impact --oracle");
    }
    for (flag, value) in &args.flags {
        match flag.as_str() {
            "oracle" | "batch" | "sites" | "json" if value == "true" => {}
            "root" | "C" if !value.is_empty() => {}
            _ => bail!("invalid option for impact --oracle: --{flag}"),
        }
    }
    if args.flag("root").is_some() && args.flag("C").is_some() {
        bail!("choose either -C or --root");
    }
    let target = match (args.on("batch"), args.positional.as_slice()) {
        (true, []) => None,
        (false, [target]) => Some(target),
        _ => bail!("usage: repomap impact --oracle [--sites] [-C ROOT] <path:line#name | --batch>"),
    };

    let sites = args.on("sites");
    let oracle = if sites { Oracle::with_sites(&args.root())? } else { Oracle::build(&args.root())? };
    let mut out = io::stdout().lock();
    let mut respond = |target: &str| -> Result<()> {
        let result = if sites {
            oracle.query_sites(target).map(|answer| serde_json::to_writer(&mut out, &answer))
        } else {
            oracle.query(target).map(|answer| serde_json::to_writer(&mut out, &answer))
        };
        result.unwrap_or_else(|err| serde_json::to_writer(&mut out, &json!({"error": err.to_string()})))?;
        out.write_all(b"\n")?;
        out.flush()?;
        Ok(())
    };
    if let Some(target) = target {
        return respond(target);
    }
    for line in io::stdin().lock().lines() {
        respond(&line?)?;
    }
    Ok(())
}
