use crate::note::encode_note;
use crate::{HandoffError, MAX_NOTE_BYTES, Note, parse_note};
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMPORARY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub fn validate_note_path(path: &Path) -> Result<(), HandoffError> {
    let leaf = path
        .as_os_str()
        .as_bytes()
        .rsplit(|byte| *byte == b'/')
        .next();
    if !path.is_absolute() || matches!(leaf, None | Some(b"" | b"." | b"..")) {
        return Err(HandoffError::usage(
            "handoff note destination must be an absolute file path",
        ));
    }
    Ok(())
}

fn destination(path: &Path) -> Result<PathBuf, HandoffError> {
    validate_note_path(path)?;
    let Some(Component::Normal(name)) = path.components().next_back() else {
        return Err(HandoffError::usage(
            "handoff note destination requires a file name",
        ));
    };
    let parent = path
        .parent()
        .ok_or_else(|| HandoffError::usage("handoff note destination requires a parent"))?
        .canonicalize()
        .map_err(|_| HandoffError::usage("handoff note parent is unavailable"))?;
    let metadata = fs::symlink_metadata(&parent)
        .map_err(|_| HandoffError::unexpected("cannot inspect handoff note parent"))?;
    if !metadata.is_dir() || metadata.permissions().mode() & 0o777 != 0o700 {
        return Err(HandoffError::usage(
            "handoff note parent must be a private directory with mode 0700",
        ));
    }
    Ok(parent.join(name))
}

fn matches_existing(path: &Path, note: &Note) -> Result<bool, HandoffError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => {
            return Err(HandoffError::unexpected(
                "cannot inspect existing handoff note",
            ));
        }
    };
    if !metadata.is_file() || metadata.permissions().mode() & 0o777 != 0o600 {
        return Err(HandoffError::usage(
            "handoff note destination is not a private regular file",
        ));
    }
    let mut input = Vec::new();
    File::open(path)
        .map_err(|_| HandoffError::unexpected("cannot read existing handoff note"))?
        .take(
            u64::try_from(MAX_NOTE_BYTES)
                .map_err(|_| HandoffError::unexpected("unsupported note size"))?
                + 1,
        )
        .read_to_end(&mut input)
        .map_err(|_| HandoffError::unexpected("cannot read existing handoff note"))?;
    if parse_note(&input)? != *note {
        return Err(HandoffError::usage(
            "handoff note destination contains a different note",
        ));
    }
    Ok(true)
}

fn sync_parent(parent: &Path) -> Result<(), HandoffError> {
    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|_| HandoffError::unexpected("cannot synchronize handoff note directory"))
}

fn publish(mut file: File, staging: &Path, path: &Path, note: &Note) -> Result<(), HandoffError> {
    let bytes = encode_note(note)?;
    file.set_permissions(Permissions::from_mode(0o600))
        .and_then(|()| file.write_all(&bytes))
        .and_then(|()| file.sync_all())
        .map_err(|_| HandoffError::unexpected("cannot write private handoff note staging"))?;
    match fs::hard_link(staging, path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if matches_existing(path, note)? {
                Ok(())
            } else {
                Err(HandoffError::unexpected(
                    "handoff note publication changed unexpectedly",
                ))
            }
        }
        Err(_) => Err(HandoffError::unexpected("cannot publish handoff note")),
    }
}

/// # Errors
/// Refuses invalid notes, unsafe destinations and divergent replays; reports filesystem failures without exposing private input.
pub fn write_note(path: &Path, input: &[u8]) -> Result<(), HandoffError> {
    let note = parse_note(input)?;
    let path = destination(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| HandoffError::unexpected("handoff note parent disappeared"))?;
    if matches_existing(&path, &note)? {
        return sync_parent(parent);
    }
    let staging = parent.join(format!(
        ".agent-handoff-note-{}-{}.tmp",
        std::process::id(),
        TEMPORARY_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&staging)
        .map_err(|_| HandoffError::unexpected("cannot create private handoff note staging"))?;
    let result = publish(file, &staging, &path, &note);
    let cleanup = fs::remove_file(&staging);
    match (result, cleanup) {
        (Err(mut error), Err(_)) => {
            error
                .message
                .push_str("; cannot remove handoff note staging");
            Err(error)
        }
        (Err(error), Ok(())) => Err(error),
        (Ok(()), Err(_)) => Err(HandoffError::unexpected(
            "cannot remove handoff note staging",
        )),
        (Ok(()), Ok(())) => sync_parent(parent),
    }
}
