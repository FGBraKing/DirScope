//! CLI output module.

pub mod json;
pub mod messages;
pub mod text;

use crate::exit;

/// Failure envelope for a Ctrl-C interrupt, kept here so `--json` matches every other error.
pub fn interrupt_envelope(command: &str) -> json::Envelope<()> {
    json::failure::<()>(
        command,
        messages::INTERRUPTED_KIND,
        messages::INTERRUPTED.to_owned(),
        exit::INTERRUPTED,
        Vec::new(),
    )
}

/// Prints the Ctrl-C notice in the same envelope as other CLI errors under `--json`.
pub fn interrupted(command: &str, json: bool) {
    if json {
        json::print(&interrupt_envelope(command));
    } else {
        eprintln!("{}", messages::INTERRUPTED);
    }
}
