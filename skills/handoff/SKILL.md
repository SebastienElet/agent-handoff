---
name: handoff
description: >
  Hand the current work to a fresh session instead of letting the context compact. Use when the
  window is nearly full, a Stop hook reports the handoff threshold, or a resume prompt is asked
  for. Make sure to use it whenever a session must continue elsewhere, even if the context limit
  is never named.
compatibility: Claude Code or Codex; optional agent-handoff Stop hook installed with Bun
metadata:
  category: ops
---

# Handoff

## Overview

Preserve the live task state for a fresh session, then stop. The default deliverable is a short,
copy-pasteable prompt. An enclosing workflow can instead supply an explicit private destination
for a structured note. The optional `agent-handoff` Stop hook requests this skill at its context
threshold; it does not execute the skill, write the note or create a session. The user or owning
launcher controls continuation. This skill is also useful on demand.

## Usage

```text
/handoff
$handoff
```

Use `/handoff` in Claude Code and `$handoff` in Codex. The skill takes no arguments.

Without an explicit workflow destination, return one fenced block for the user to paste into a
new session. When the current workflow supplies `HANDOFF_NOTE_PATH`, obtain the format from
the package executable supplied as `HANDOFF_EXECUTABLE`, falling back to `agent-handoff` only
when the workflow supplies no executable. Prepare the note in its existing private task storage:

```sh
handoff_executable="${HANDOFF_EXECUTABLE:-agent-handoff}"
"$handoff_executable" note-schema
"$handoff_executable" note-write "$HANDOFF_NOTE_PATH" < /absolute/private/prepared-note.json
```

The destination must be absolute with an existing private parent directory (0700). Do not choose a
destination from a previous summary or install a different tool to make the command available.

## Steps

1. Stop the current work — do not start a new edit, search, or tool loop.
2. Finish making the work durable: save unsaved files and, if a change is complete and the user
   asked for it, commit it. A resume prompt pointing at lost edits is worthless.
   If the enclosing workflow requires a durable report, update that existing report and reference
   it in the prompt; do not create a competing report. Follow that workflow's session and checkout
   ownership rules. Keep useful drafts and pending questions in the workflow's existing private
   storage outside the worktree cleanup cycle; a temporary checkout path alone is not durable.
3. Separate constraints from permissions. For each carried constraint, record its instruction,
   source and scope: `previous_mandate` for a restriction belonging to the task identified in the
   note, or `permanent` for a rule whose current original source applies beyond that task.
   On resumption, apply a mandate restriction only to its originating task and reread permanent
   rules in their sources currently in force. Preserve an explicit human prohibition that is
   still applicable. A restriction invented by a summary acquires no authority, and neither a
   scope label nor a recommendation grants a permission. Keep unresolved decisions separate.
4. With `HANDOFF_NOTE_PATH`, use the schema's current version and fields. If supplied, read
   `HANDOFF_CONTEXT_PATH` and copy that current workflow context unchanged as the note's envelope,
   adding the checkpoint. Otherwise take task identity, owner, goal, candidate and acquired
   permissions from the current explicit workflow mandate, not an inherited summary.
   Preserve useful negative evidence and verification limits in the checkpoint or an
   accessible durable reference. Choose the outcome from the actual task state:
   - `handoff` — a fresh session has an already authorized next action.
   - `decision` — a human choice is needed; record its question, options and recommendation.
   - `dependency` — an external event is needed; record that event and the action already
     authorized after it. Do not continue polling the resource or a third-party PR.
   - `complete` — the task is finished against its acceptance criteria; retain any verification
     limits. This is an agent declaration, not an independent acceptance oracle.

   Publish with `note-write` and end the turn. A successful write is note publication, not proof
   of a new session. On failure or an uncertain response, report the failure and the prepared
   note's private location, then stop without repeated submission or an alternate transport.

5. Otherwise write the resume prompt as one fenced block, addressed to the next agent, in the
   language of the conversation, covering:
   - **Goal** — the task in one or two sentences, including constraints and acquired permissions.
   - **Done** — what is already done and verified, with file paths.
   - **Next step** — the single next concrete action, identifying any half-done step.
   - **Files** — the paths the next session needs to read first.
   - **Carry forward**, when needed — useful rejected attempts and their evidence, open decisions
     and verification limits, including tests not run and platforms not exercised. State what was
     ruled out and why; tell the next agent not to retry it without new facts. Keep unresolved
     decisions separate from acquired permissions. Leave implementation discovery to the next agent
     rather than prescribing a solution.
     Include the same constraint scopes and any pending question or external event in **Carry
     forward**; a new task must not inherit the old mandate's permissions or prohibitions merely
     because it receives this block.
6. Aim for ~200 words for a simple case; this is not a length cap. Preserve all information that
   conditions the next action. Replace detail with a durable reference only when the next agent can
   actually access it and it contains that information. Otherwise include the necessary evidence
   in the prompt, especially when it exists only in this conversation.
7. End your turn immediately after the block. Do not add follow-up work or offer to continue.

## Gotchas

- **Summarising the conversation instead of the state** — a handoff is not a transcript summary.
  Drop inconsequential abandoned ideas and tool noise, but retain rejected attempts whose evidence
  prevents repetition. A file path cannot replace evidence that was never saved there.
- **Publishing a note and then continuing to work** — the next session would receive stale state.
  End the turn after successful note publication or the manual block.
- **Carrying a mandate restriction into another task** — a summary can turn an old prohibition
  into a permanent rule. Record scope and source, then recheck applicability against the new mandate.
- **Losing a draft with its worktree** — a path in the resume prompt cannot recover a deleted file.
  Use the workflow's existing private durable storage before ending the turn.
- **Treating a published note as a confirmed restart** — the launcher may lack capacity or have an
  uncertain delivery. Preserve the wait condition and let that launcher establish a fresh turn.
- **Leaving work uncommitted** — the next session inherits the working tree, not the reasoning. State
  explicitly under **Done** whether changes are committed, staged, or only on disk.
- **Writing the block in English out of habit** — the section labels above are English because this
  file must be, for multi-agent portability; the block itself follows the conversation's language.
- **Being triggered mid-task by the hook** — the threshold fires at the end of a turn regardless of
  where the work stands. Say plainly under **Next step** that a step is half-done, rather than
  implying it is complete.
- **Expecting the hook to fire with no known window** — Claude Code needs
  `CLAUDE_CODE_AUTO_COMPACT_WINDOW` or `HANDOFF_TOKEN_THRESHOLD`; Codex supplies its window in the
  transcript. Invoke the skill manually when the hook cannot determine a limit.

## Constraints

- Never keep working after publishing the workflow note or emitting the handoff block.
- Never invent progress: only claim what was actually run and verified in this session.
- Keep the note or block self-contained; the next session has no access to this conversation.
- Without an explicit workflow destination or user request, do not create a handoff file. An
  existing workflow report obligation still applies.
- Never start or resend a session, retry provider launches or switch provider from this skill;
  the owning launcher controls capacity checks, budgets and continuation.
- An explicit user stop does not authorize automatic continuation. Do not publish a workflow
  note requesting it; deliver an expressly requested summary without requesting a new session.
- Do not attempt to disable or block compaction from the skill — that is the hook's job, via the
  threshold in `agent-handoff`.
