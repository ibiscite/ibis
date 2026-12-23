//! Shell completions, generated from the same Clap tree as the parser. The
//! script never runs Ibis, reads a library or guesses citation keys.
use clap::{Command, ValueHint};
use clap_complete::Shell;

/// The bash script keeps a file name with spaces whole only for this hint.
fn file_names(command: Command) -> Command {
    command
        .mut_args(|arg| match arg.get_value_hint() {
            ValueHint::AnyPath => arg.value_hint(ValueHint::FilePath),
            _ => arg,
        })
        .mut_subcommands(file_names)
}

pub(super) fn generate(root: Command, shell: Shell) -> String {
    let mut script = Vec::new();
    clap_complete::generate(shell, &mut file_names(root), "ibis", &mut script);
    String::from_utf8_lossy(&script).into_owned()
}
