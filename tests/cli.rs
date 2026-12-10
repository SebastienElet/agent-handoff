#![cfg(test)]

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

use agent_handoff::{Environment, HandoffError, run_agent_handoff};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use tempfile::TempDir;

#[path = "cli/runtime_parity.rs"]
mod runtime_parity;

const CLAUDE_BLOCK: &[u8] = b"{\n  \"decision\": \"block\",\n  \"reason\": \"Context is at 85k tokens, past the 85k handoff threshold. Start no new work. Use /handoff to emit the resume prompt for a fresh session, preserving useful rejected attempts and their evidence, constraints and permissions, open decisions, verification limits and unfinished work, then stop.\"\n}\n";

struct Fixture {
    root: TempDir,
    home: PathBuf,
    state: PathBuf,
    transcript: PathBuf,
}

struct FailingWriter;

impl Write for FailingWriter {
    fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("write failed"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Fixture {
    fn new() -> io::Result<Self> {
        let root = TempDir::new()?;
        Ok(Self {
            home: root.path().join("home"),
            state: root.path().join("state"),
            transcript: root.path().join("transcript.jsonl"),
            root,
        })
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_agent-handoff"));
        command
            .current_dir(self.root.path())
            .env_clear()
            .env("HOME", &self.home)
            .env("XDG_STATE_HOME", &self.state)
            .env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "100000");
        command
    }

    fn sentinel(&self, session_id: &str) -> PathBuf {
        self.state.join("dotfiles/handoff").join(session_id)
    }

    fn write_claude_usage(&self, used: u64) -> io::Result<()> {
        let record = r#"{"type":"assistant","isSidechain":false,"message":{"usage":{"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"input_tokens":USED}}}"#
            .replace("USED", &used.to_string());
        fs::write(&self.transcript, format!("{record}\n"))
    }
}

fn event(transcript: &Path, session_id: &str, stop_hook_active: bool) -> Vec<u8> {
    format!(
        "{{\"hook_event_name\":\"Stop\",\"session_id\":\"{session_id}\",\"stop_hook_active\":{stop_hook_active},\"transcript_path\":\"{}\"}}",
        transcript.display()
    )
    .into_bytes()
}

fn start(mut command: Command) -> io::Result<Child> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

fn write_input(child: &mut Child, input: &[u8]) -> io::Result<()> {
    child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("child stdin is not piped"))?
        .write_all(input)
}

fn run(command: Command, input: &[u8]) -> io::Result<Output> {
    let mut child = start(command)?;
    write_input(&mut child, input)?;
    child.wait_with_output()
}

fn run_event(fixture: &Fixture, session_id: &str) -> io::Result<Output> {
    run(
        fixture.command(),
        &event(&fixture.transcript, session_id, false),
    )
}

fn assert_clean_success(output: &Output) {
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"");
    assert_eq!(output.stderr, b"");
}

#[test]
fn below_threshold_usage_exits_cleanly_without_creating_a_sentinel() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_claude_usage(84_999)?;

    let output = run_event(&fixture, "below")?;

    assert_clean_success(&output);
    assert!(!fixture.sentinel("below").exists());
    Ok(())
}

#[test]
fn threshold_usage_writes_exact_block_bytes_and_suppresses_replay() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_claude_usage(85_000)?;

    let output = run_event(&fixture, "block")?;

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, CLAUDE_BLOCK);
    assert_eq!(output.stderr, b"");
    assert_eq!(fs::read(fixture.sentinel("block"))?, b"");
    fs::remove_file(&fixture.transcript)?;
    assert_clean_success(&run_event(&fixture, "block")?);
    assert!(!fixture.home.exists());
    Ok(())
}

#[test]
fn codex_stop_uses_the_transcript_window_and_requests_the_codex_skill() -> TestResult {
    let fixture = Fixture::new()?;
    fs::write(
        &fixture.transcript,
        br#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":85000},"model_context_window":100000}}}"#,
    )?;
    let input = serde_json::json!({
        "event": "Stop",
        "session_id": "codex",
        "transcript_path": fixture.transcript,
    });
    let mut command = fixture.command();
    command.env_remove("CLAUDE_CODE_AUTO_COMPACT_WINDOW");

    let output = run(command, &serde_json::to_vec(&input)?)?;

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stderr, b"");
    let decision: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(
        decision.get("decision").and_then(serde_json::Value::as_str),
        Some("block")
    );
    assert!(
        decision
            .get("reason")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|reason| reason.contains("Use $handoff"))
    );
    assert_eq!(fs::read(fixture.sentinel("codex"))?, b"");
    Ok(())
}

#[test]
fn concurrent_invocations_emit_exactly_one_request() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_claude_usage(85_000)?;
    let input = event(&fixture.transcript, "concurrent", false);
    let mut children = (0..16)
        .map(|_| start(fixture.command()))
        .collect::<io::Result<Vec<_>>>()?;
    for child in &mut children {
        write_input(child, &input)?;
    }

    let mut requests = 0;
    for child in children {
        let output = child.wait_with_output()?;
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stderr, b"");
        if !output.stdout.is_empty() {
            assert_eq!(output.stdout, CLAUDE_BLOCK);
            requests += 1;
        }
    }
    assert_eq!(requests, 1);
    assert_eq!(fs::read(fixture.sentinel("concurrent"))?, b"");
    Ok(())
}

#[test]
fn output_write_errors_are_classified_as_unexpected_after_sentinel_creation() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_claude_usage(85_000)?;
    let environment = Environment {
        claude_code_auto_compact_window: Some("100000".into()),
        xdg_state_home: Some(fixture.state.as_os_str().to_owned()),
        home: Some(fixture.home.as_os_str().to_owned()),
        ..Environment::default()
    };

    let error = run_agent_handoff(
        &event(&fixture.transcript, "write-error", false),
        &environment,
        &mut FailingWriter,
    )
    .err()
    .ok_or("expected operation to fail")?;

    assert_eq!(error, HandoffError::unexpected("unexpected failure"));
    assert!(fixture.sentinel("write-error").is_file());
    Ok(())
}

#[test]
fn transcript_read_errors_use_the_usage_exit_contract_without_a_sentinel() -> TestResult {
    let fixture = Fixture::new()?;

    let output = run_event(&fixture, "missing")?;

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    assert_eq!(output.stderr, b"agent-handoff: cannot read transcript\n");
    assert!(!fixture.sentinel("missing").exists());
    Ok(())
}

#[test]
fn invalid_transcripts_do_not_create_a_sentinel() -> TestResult {
    let fixture = Fixture::new()?;
    fs::write(&fixture.transcript, b"not-json\n")?;

    let output = run_event(&fixture, "invalid")?;

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    assert_eq!(
        output.stderr,
        b"agent-handoff: malformed transcript JSON at retained line 1\n"
    );
    assert!(!fixture.sentinel("invalid").exists());
    Ok(())
}

#[test]
fn transcripts_without_usage_records_exit_cleanly_without_a_sentinel() -> TestResult {
    let fixture = Fixture::new()?;
    fs::write(
        &fixture.transcript,
        b"{\"type\":\"user\",\"isSidechain\":false}\n",
    )?;

    let output = run_event(&fixture, "no-usage")?;

    assert_clean_success(&output);
    assert!(!fixture.sentinel("no-usage").exists());
    Ok(())
}

#[test]
fn invalid_stdin_uses_the_usage_exit_contract() -> TestResult {
    let fixture = Fixture::new()?;

    let output = run(fixture.command(), b"not-json")?;

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    assert_eq!(
        output.stderr,
        b"agent-handoff: invalid hook event: expected JSON\n"
    );
    assert!(!fixture.state.exists());
    Ok(())
}

#[test]
fn invalid_claude_windows_do_not_create_state() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_claude_usage(85_000)?;
    let mut command = fixture.command();
    command.env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "invalid");

    let output = run(command, &event(&fixture.transcript, "window", false))?;

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    assert_eq!(
        output.stderr,
        b"agent-handoff: invalid CLAUDE_CODE_AUTO_COMPACT_WINDOW\n"
    );
    assert!(!fixture.state.exists());
    Ok(())
}

#[test]
fn invalid_thresholds_do_not_create_a_sentinel() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_claude_usage(90_000)?;
    let mut command = fixture.command();
    command.env("HANDOFF_TOKEN_THRESHOLD", "invalid");

    let output = run(command, &event(&fixture.transcript, "threshold", false))?;

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    assert_eq!(
        output.stderr,
        b"agent-handoff: invalid HANDOFF_TOKEN_THRESHOLD\n"
    );
    assert!(!fixture.sentinel("threshold").exists());
    Ok(())
}

#[test]
fn invalid_sentinel_types_use_the_unexpected_exit_contract() -> TestResult {
    let fixture = Fixture::new()?;
    let sentinel = fixture.sentinel("directory");
    fs::create_dir_all(&sentinel)?;

    let output = run_event(&fixture, "directory")?;

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout, b"");
    assert_eq!(
        output.stderr,
        b"agent-handoff: cannot inspect handoff sentinel\n"
    );
    Ok(())
}

#[test]
fn recursive_stop_returns_before_environment_and_transcript_access() -> TestResult {
    let fixture = Fixture::new()?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_agent-handoff"));
    command.env_clear();

    let output = run(command, &event(&fixture.transcript, "recursive", true))?;

    assert_clean_success(&output);
    Ok(())
}

#[test]
fn a_historical_sentinel_survives_without_transcript_or_window_access() -> TestResult {
    let fixture = Fixture::new()?;
    let sentinel = fixture.sentinel("existing");
    fs::create_dir_all(sentinel.parent().ok_or("fixture path has no parent")?)?;
    fs::write(&sentinel, b"historical")?;
    let mut command = fixture.command();
    command.env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "invalid");

    let output = run(command, &event(&fixture.transcript, "existing", false))?;

    assert_clean_success(&output);
    assert_eq!(fs::read(&sentinel)?, b"historical");
    Ok(())
}

#[test]
fn extra_cli_arguments_are_ignored() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_claude_usage(84_999)?;
    let mut command = fixture.command();
    command.arg("ignored");

    let output = run(
        command,
        &event(&fixture.transcript, "extra-argument", false),
    )?;

    assert_clean_success(&output);
    assert!(!fixture.sentinel("extra-argument").exists());
    Ok(())
}
