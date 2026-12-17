//! Writes the code elements VOYANTCLAIR identifies after Pass 2 (no evaluation, no matching).

use anyhow::{Context, Result};
use clap::Parser;
use cli::code_elements_export::export;
use cli::get_raw_project_ir;
use std::{fs, path::PathBuf};

#[derive(Parser, Debug)]
#[command(about = "Export identified endpoints, REST calls and message edges with file and line")]
struct Args {
    #[arg(short = 'p', long, value_name = "DIR")]
    project_dir: PathBuf,

    #[arg(short = 'o', long, value_name = "FILE")]
    output_file: PathBuf,
}

fn main() -> Result<()> {
    let args = Args::parse();
    anyhow::ensure!(
        args.project_dir.is_dir(),
        "Project directory does not exist"
    );
    let ir = get_raw_project_ir(&args.project_dir)?;
    let elements = export(&ir, &args.project_dir);
    let json = serde_json::to_string_pretty(&elements)?;
    fs::write(&args.output_file, json)
        .with_context(|| format!("Failed to write {:?}", args.output_file))?;
    Ok(())
}
