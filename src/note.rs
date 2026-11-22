use crate::HandoffError;
use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::Path;

pub const MAX_NOTE_BYTES: usize = 1_048_576;

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    #[schemars(range(min = 1, max = 1))]
    pub format_version: u8,
    pub task_id: String,
    pub owner: String,
    pub goal: String,
    pub candidate: Candidate,
    pub permissions: Vec<String>,
    pub checkpoint: Checkpoint,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub repository: String,
    pub head: String,
    pub branch: String,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub outcome: Outcome,
    pub summary: String,
    pub next_action: String,
    pub constraints: Vec<Constraint>,
    #[serde(deserialize_with = "required_option")]
    pub decision: Option<Decision>,
    #[serde(deserialize_with = "required_option")]
    pub dependency: Option<Dependency>,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Handoff,
    Decision,
    Dependency,
    Complete,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    pub scope: ConstraintScope,
    pub instruction: String,
    pub source: String,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintScope {
    PreviousMandate,
    Permanent,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub question: String,
    pub options: Vec<String>,
    pub recommendation: String,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    pub event: String,
    pub authorized_action: String,
}

fn required_option<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(deserializer)
}

fn require(condition: bool, message: &'static str) -> Result<(), HandoffError> {
    if condition {
        Ok(())
    } else {
        Err(HandoffError::usage(message))
    }
}

impl Note {
    /// # Errors
    /// Returns a usage error for unsupported versions, missing identity, invalid candidates or inconsistent checkpoints.
    pub fn validate(&self) -> Result<(), HandoffError> {
        require(self.format_version == 1, "unsupported handoff note version")?;
        for text in [
            &self.task_id,
            &self.owner,
            &self.goal,
            &self.candidate.branch,
            &self.checkpoint.summary,
        ] {
            require(
                !text.trim().is_empty(),
                "handoff note identity, candidate or summary is empty",
            )?;
        }
        require(
            Path::new(&self.candidate.repository).is_absolute(),
            "handoff note repository must be absolute",
        )?;
        require(
            matches!(self.candidate.head.len(), 40 | 64)
                && self
                    .candidate
                    .head
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit()),
            "handoff note candidate requires a full Git object identifier",
        )?;
        require(
            self.permissions
                .iter()
                .all(|value| !value.trim().is_empty()),
            "handoff note permission is empty",
        )?;
        for constraint in &self.checkpoint.constraints {
            require(
                !constraint.instruction.trim().is_empty() && !constraint.source.trim().is_empty(),
                "handoff note constraints require instruction and source",
            )?;
        }
        self.checkpoint.validate()
    }
}

impl Checkpoint {
    fn validate(&self) -> Result<(), HandoffError> {
        require(
            (self.outcome == Outcome::Decision) == self.decision.is_some()
                && (self.outcome == Outcome::Dependency) == self.dependency.is_some(),
            "inconsistent handoff waiting state",
        )?;
        require(
            self.outcome == Outcome::Complete || !self.next_action.trim().is_empty(),
            "handoff note next action is empty",
        )?;
        if let Some(decision) = &self.decision {
            require(
                !decision.question.trim().is_empty()
                    && !decision.options.is_empty()
                    && decision
                        .options
                        .iter()
                        .all(|option| !option.trim().is_empty())
                    && decision.options.contains(&decision.recommendation),
                "handoff decision requires question, options and a recommended option",
            )?;
        }
        if let Some(dependency) = &self.dependency {
            require(
                !dependency.event.trim().is_empty()
                    && !dependency.authorized_action.trim().is_empty(),
                "handoff dependency requires event and authorized action",
            )?;
        }
        Ok(())
    }
}

/// # Errors
/// Returns a usage error for oversized, malformed or inconsistent notes without echoing private input.
pub fn parse_note(input: &[u8]) -> Result<Note, HandoffError> {
    require(
        input.len() <= MAX_NOTE_BYTES,
        "handoff note exceeds size limit",
    )?;
    let note: Note = serde_json::from_slice(input)
        .map_err(|_| HandoffError::usage("invalid structured handoff note"))?;
    note.validate()?;
    Ok(note)
}

/// # Errors
/// Returns a usage error for invalid notes or an unexpected error when normalization fails.
pub fn normalize_note(input: &[u8]) -> Result<Vec<u8>, HandoffError> {
    encode_note(&parse_note(input)?)
}

pub fn encode_note(note: &Note) -> Result<Vec<u8>, HandoffError> {
    let mut bytes = serde_json::to_vec(note)
        .map_err(|_| HandoffError::unexpected("cannot serialize handoff note"))?;
    bytes.push(b'\n');
    require(
        bytes.len() <= MAX_NOTE_BYTES,
        "normalized handoff note exceeds size limit",
    )?;
    Ok(bytes)
}

/// # Errors
/// Returns an unexpected error if the schema cannot be serialized.
pub fn note_schema() -> Result<Vec<u8>, HandoffError> {
    let schema = SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<Note>();
    let mut bytes = serde_json::to_vec(&schema)
        .map_err(|_| HandoffError::unexpected("cannot serialize handoff note schema"))?;
    bytes.push(b'\n');
    Ok(bytes)
}
