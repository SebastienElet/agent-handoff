use agent_handoff::{
    Environment, HandoffError, MAX_NOTE_BYTES, normalize_note, note_schema, run_agent_handoff,
    write_note,
};
use std::io::{self, Read, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "agent-handoff: {}", error.message);
            ExitCode::from(error.exit_code)
        }
    }
}

fn run() -> Result<(), HandoffError> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments
        .first()
        .is_some_and(|command| command == "note-schema")
    {
        if arguments.len() != 1 {
            return Err(HandoffError::usage("note-schema takes no arguments"));
        }
        return io::stdout()
            .lock()
            .write_all(&note_schema()?)
            .map_err(|_| HandoffError::unexpected("cannot write handoff note schema"));
    }
    if arguments
        .first()
        .is_some_and(|command| command == "note-validate")
    {
        if arguments.len() != 1 {
            return Err(HandoffError::usage("note-validate takes no arguments"));
        }
        let input = read_note_input()?;
        return io::stdout()
            .lock()
            .write_all(&normalize_note(&input)?)
            .map_err(|_| HandoffError::unexpected("cannot write normalized handoff note"));
    }
    if arguments
        .first()
        .is_some_and(|command| command == "note-write")
    {
        let [_, destination] = arguments.as_slice() else {
            return Err(HandoffError::usage(
                "note-write requires one absolute file path",
            ));
        };
        return write_note(std::path::Path::new(destination), &read_note_input()?);
    }
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .read_to_end(&mut input)
        .map_err(|_| HandoffError::unexpected("unexpected failure"))?;
    run_agent_handoff(&input, &Environment::current(), &mut io::stdout().lock())
}

fn read_note_input() -> Result<Vec<u8>, HandoffError> {
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(
            u64::try_from(MAX_NOTE_BYTES)
                .map_err(|_| HandoffError::unexpected("unsupported note size"))?
                + 1,
        )
        .read_to_end(&mut input)
        .map_err(|_| HandoffError::unexpected("cannot read handoff note"))?;
    if input.len() > MAX_NOTE_BYTES {
        return Err(HandoffError::usage("handoff note exceeds size limit"));
    }
    Ok(input)
}
