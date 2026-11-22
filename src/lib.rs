mod decision;
mod environment;
mod error;
mod event;
mod note;
mod note_file;
mod run;
mod state;
mod transcript;

pub use decision::{handoff_output, select_threshold};
pub use environment::Environment;
pub use error::HandoffError;
pub use event::{HookEvent, parse_hook_event};
pub use note::{
    Candidate, Checkpoint, Constraint, ConstraintScope, Decision, Dependency, MAX_NOTE_BYTES, Note,
    Outcome, normalize_note, note_schema, parse_note,
};
pub use note_file::write_note;
pub use run::run_agent_handoff;
pub use state::{SentinelState, create_sentinel, inspect_sentinel, state_root};
pub use transcript::{Agent, Usage, find_latest_usage};
