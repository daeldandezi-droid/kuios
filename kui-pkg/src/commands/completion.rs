//! Shell completion generation

use clap::{Args, CommandFactory};
use crate::Cli;
use std::io;

#[derive(Args, Debug)]
pub struct CompletionArgs {
    /// Shell to generate completions for
    #[arg(value_enum)]
    pub shell: Shell,

    /// Output file (stdout if not specified)
    #[arg(short, long)]
    pub output: Option<String>,
}

#[derive(clap::ValueEnum, Clone, Debug)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
    PowerShell,
    Elvish,
}

pub fn cmd_completion(args: CompletionArgs) -> Result<()> {
    let mut cmd = Cli::command();

    let shell = match args.shell {
        Shell::Bash => clap_complete::Shell::Bash,
        Shell::Zsh => clap_complete::Shell::Zsh,
        Shell::Fish => clap_complete::Shell::Fish,
        Shell::PowerShell => clap_complete::Shell::PowerShell,
        Shell::Elvish => clap_complete::Shell::Elvish,
    };

    if let Some(output) = args.output {
        let mut file = std::fs::File::create(output)
            .map_err(|e| crate::error::Error::Io(e))?;
        clap_complete::generate(shell, &mut cmd, "kui-pkg", &mut file);
    } else {
        clap_complete::generate(shell, &mut cmd, "kui-pkg", &mut io::stdout());
    }

    Ok(())
}