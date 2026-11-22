#![cfg(test)]

use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output, Stdio};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn replace(note: &mut Value, pointer: &str, value: Value) -> TestResult {
    *note
        .pointer_mut(pointer)
        .ok_or("fixture pointer unavailable")? = value;
    Ok(())
}

fn sample_note() -> Value {
    json!({
        "format_version":1,
        "task_id":"task-747",
        "owner":"fixture-owner",
        "goal":"Resume the synthetic task",
        "candidate":{"repository":"/synthetic/repository","head":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","branch":"issue-747"},
        "permissions":["read synthetic files"],
        "checkpoint":{
            "outcome":"handoff","summary":"A private draft is ready","next_action":"Read the saved draft",
            "constraints":[
                {"scope":"previous_mandate","instruction":"No publication for this task","source":"original mandate"},
                {"scope":"permanent","instruction":"Respect current project conventions","source":"AGENTS.md"}
            ],
            "decision":null,"dependency":null
        }
    })
}

fn invoke(arguments: &[&str], input: &[u8]) -> io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent-handoff"))
        .args(arguments)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("stdin unavailable"))?
        .write_all(input)?;
    child.wait_with_output()
}

#[test]
fn validate_keeps_task_identity_and_constraint_scopes_in_the_runtime_note() -> TestResult {
    let note = sample_note();
    let result = invoke(&["note-validate"], &serde_json::to_vec_pretty(&note)?)?;
    assert_eq!(result.status.code(), Some(0));
    assert!(result.stderr.is_empty());
    let normalized: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(normalized, note);
    Ok(())
}

#[test]
fn write_publishes_one_private_note_and_accepts_only_identical_replays() -> TestResult {
    let directory = tempfile::tempdir()?;
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))?;
    let destination = directory.path().join("note.json");
    let destination = destination.to_str().ok_or("non UTF-8 fixture")?;
    let note = sample_note();
    let initial = invoke(&["note-write", destination], &serde_json::to_vec(&note)?)?;
    assert_eq!(
        initial.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&initial.stderr)
    );
    assert!(initial.stdout.is_empty());
    assert!(initial.stderr.is_empty());
    assert_eq!(
        fs::metadata(destination)?.permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(destination)?)?,
        note
    );
    let before = fs::read(destination)?;
    let replay = invoke(
        &["note-write", destination],
        &serde_json::to_vec_pretty(&note)?,
    )?;
    assert_eq!(replay.status.code(), Some(0));
    let mut different = note;
    replace(
        &mut different,
        "/checkpoint/summary",
        json!("A different proposed note"),
    )?;
    let divergent = invoke(
        &["note-write", destination],
        &serde_json::to_vec(&different)?,
    )?;
    assert_eq!(divergent.status.code(), Some(1));
    assert_eq!(fs::read(destination)?, before);
    assert_eq!(fs::read_dir(directory.path())?.count(), 1);
    Ok(())
}

#[test]
fn a_staging_collision_never_removes_a_file_owned_by_another_operation() -> TestResult {
    let directory = tempfile::tempdir()?;
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))?;
    let destination = directory.path().join("note.json");
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent-handoff"))
        .arg("note-write")
        .arg(&destination)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let existing = directory
        .path()
        .join(format!(".agent-handoff-note-{}-0.tmp", child.id()));
    fs::write(&existing, b"unrelated private artifact")?;
    child
        .stdin
        .take()
        .ok_or("stdin unavailable")?
        .write_all(&serde_json::to_vec(&sample_note())?)?;
    let output = child.wait_with_output()?;
    assert_eq!(output.status.code(), Some(3));
    assert!(existing.exists());
    assert_eq!(fs::read(existing)?, b"unrelated private artifact");
    assert!(!destination.exists());
    Ok(())
}

#[test]
fn invalid_structures_and_unknown_contract_values_are_refused_without_echoing_data() -> TestResult {
    let cases = [
        ("/format_version", json!(2)),
        ("/task_id", json!(" ")),
        ("/owner", json!("")),
        ("/candidate/repository", json!("relative/repository")),
        ("/candidate/head", json!("short")),
        ("/permissions", json!([""])),
        ("/checkpoint/outcome", json!("unknown-state")),
        ("/checkpoint/next_action", json!("")),
        ("/checkpoint/constraints/0/scope", json!("unknown-scope")),
        ("/checkpoint/constraints/0/source", json!("")),
        (
            "/checkpoint/decision",
            json!({"question":"fixture-private-secret", "options":["A"], "recommendation":"A"}),
        ),
    ];
    for (pointer, invalid) in cases {
        let mut note = sample_note();
        *note
            .pointer_mut(pointer)
            .ok_or("fixture pointer unavailable")? = invalid;
        let output = invoke(&["note-validate"], &serde_json::to_vec(&note)?)?;
        assert_eq!(output.status.code(), Some(1), "{pointer}");
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("fixture-private-secret"));
    }
    let mut note = sample_note();
    note.get_mut("checkpoint")
        .and_then(Value::as_object_mut)
        .ok_or("checkpoint unavailable")?
        .remove("decision");
    assert_eq!(
        invoke(&["note-validate"], &serde_json::to_vec(&note)?)?
            .status
            .code(),
        Some(1)
    );
    let mut note = sample_note();
    note.as_object_mut()
        .ok_or("fixture object unavailable")?
        .insert(
            "private-unknown-field".into(),
            json!("fixture-private-secret"),
        );
    let output = invoke(&["note-validate"], &serde_json::to_vec(&note)?)?;
    assert_eq!(output.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("fixture-private-secret"));
    Ok(())
}

#[test]
fn structured_decisions_dependencies_and_completion_keep_their_distinct_state() -> TestResult {
    for outcome in ["decision", "dependency", "complete"] {
        let mut note = sample_note();
        replace(&mut note, "/checkpoint/outcome", json!(outcome))?;
        if outcome == "decision" {
            replace(
                &mut note,
                "/checkpoint/decision",
                json!({"question":"Which synthetic option?", "options":["A","B"],"recommendation":"B"}),
            )?;
        }
        if outcome == "dependency" {
            replace(
                &mut note,
                "/checkpoint/dependency",
                json!({"event":"third-party PR merged", "authorized_action":"rerun integration"}),
            )?;
        }
        if outcome == "complete" {
            replace(&mut note, "/checkpoint/next_action", json!(""))?;
        }
        let output = invoke(&["note-validate"], &serde_json::to_vec(&note)?)?;
        assert_eq!(output.status.code(), Some(0), "{outcome}");
        assert_eq!(serde_json::from_slice::<Value>(&output.stdout)?, note);
    }
    Ok(())
}

#[test]
fn unsafe_or_divergent_destinations_leave_their_contents_untouched() -> TestResult {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir()?;
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))?;
    let note = serde_json::to_vec(&sample_note())?;
    for path in [
        "relative-note.json".to_owned(),
        "/".to_owned(),
        format!("{}/.", directory.path().display()),
        format!("{}/new/", directory.path().display()),
        format!("{}/missing/note.json", directory.path().display()),
    ] {
        assert_eq!(
            invoke(&["note-write", &path], &note)?.status.code(),
            Some(1),
            "{path}"
        );
    }
    let target = directory.path().join("unrelated");
    fs::write(&target, b"unrelated private content")?;
    let link = directory.path().join("note.json");
    symlink(&target, &link)?;
    assert_eq!(
        invoke(&["note-write", link.to_str().ok_or("fixture path")?], &note)?
            .status
            .code(),
        Some(1)
    );
    assert_eq!(fs::read(&target)?, b"unrelated private content");
    assert!(fs::symlink_metadata(&link)?.file_type().is_symlink());
    fs::remove_file(&link)?;
    fs::create_dir(&link)?;
    assert_eq!(
        invoke(&["note-write", link.to_str().ok_or("fixture path")?], &note)?
            .status
            .code(),
        Some(1)
    );
    assert!(link.is_dir());
    Ok(())
}

#[test]
fn nonprivate_parents_and_oversized_notes_are_refused_before_publication() -> TestResult {
    let directory = tempfile::tempdir()?;
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o755))?;
    let path = directory.path().join("note.json");
    assert_eq!(
        invoke(
            &["note-write", path.to_str().ok_or("fixture path")?],
            &serde_json::to_vec(&sample_note())?
        )?
        .status
        .code(),
        Some(1)
    );
    assert!(!path.exists());
    let oversized = vec![b' '; agent_handoff::MAX_NOTE_BYTES + 1];
    let output = invoke(&["note-validate"], &oversized)?;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("size limit"));
    Ok(())
}

#[test]
fn concurrent_identical_writers_publish_one_complete_note_without_temporary_leaks() -> TestResult {
    let directory = tempfile::tempdir()?;
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))?;
    let path = directory.path().join("note.json");
    let input = std::sync::Arc::new(serde_json::to_vec(&sample_note())?);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    let workers: Vec<_> = (0..8)
        .map(|_| {
            let path = path.clone();
            let input = std::sync::Arc::clone(&input);
            let barrier = std::sync::Arc::clone(&barrier);
            std::thread::spawn(move || -> io::Result<Output> {
                barrier.wait();
                invoke(
                    &[
                        "note-write",
                        path.to_str()
                            .ok_or_else(|| io::Error::other("fixture path"))?,
                    ],
                    &input,
                )
            })
        })
        .collect();
    for worker in workers {
        let output = worker.join().map_err(|_| "writer thread failed")??;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(path)?)?,
        sample_note()
    );
    assert_eq!(fs::read_dir(directory.path())?.count(), 1);
    Ok(())
}

#[test]
fn concurrent_divergent_writers_refuse_one_proposal_without_overwriting_the_winner() -> TestResult {
    let directory = tempfile::tempdir()?;
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))?;
    let path = directory.path().join("note.json");
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let mut proposals = Vec::new();
    let mut workers = Vec::new();
    for summary in ["First proposed checkpoint", "Second proposed checkpoint"] {
        let mut note = sample_note();
        replace(&mut note, "/checkpoint/summary", json!(summary))?;
        let input = serde_json::to_vec(&note)?;
        proposals.push(note);
        let path = path.clone();
        let barrier = std::sync::Arc::clone(&barrier);
        workers.push(std::thread::spawn(move || -> io::Result<Output> {
            barrier.wait();
            invoke(
                &[
                    "note-write",
                    path.to_str()
                        .ok_or_else(|| io::Error::other("fixture path"))?,
                ],
                &input,
            )
        }));
    }
    let mut exits = Vec::new();
    for worker in workers {
        let output = worker.join().map_err(|_| "writer thread failed")??;
        exits.push(output.status.code());
    }
    exits.sort_unstable();
    assert_eq!(exits, [Some(0), Some(1)]);
    let deposited: Value = serde_json::from_slice(&fs::read(path)?)?;
    assert!(proposals.contains(&deposited));
    assert_eq!(fs::read_dir(directory.path())?.count(), 1);
    Ok(())
}
