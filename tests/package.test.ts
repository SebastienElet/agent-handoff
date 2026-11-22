import { expect, test } from "bun:test";
import {
  chmodSync,
  existsSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  mkdirSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { nativeVariant } from "../bin/platform.ts";

function noteFor(repository: string) {
  return {
    format_version: 1,
    task_id: "packaged-note",
    owner: "synthetic-owner",
    goal: "Resume the synthetic task",
    candidate: { repository, head: "a".repeat(40), branch: "synthetic" },
    permissions: ["Read the synthetic candidate"],
    checkpoint: {
      outcome: "decision",
      summary: "PRIVATE-PACKAGED-NOTE",
      next_action: "Wait for the pending choice",
      constraints: [
        {
          scope: "previous_mandate",
          instruction: "No publication for this task",
          source: "original mandate",
        },
        {
          scope: "permanent",
          instruction: "Follow current project conventions",
          source: "AGENTS.md",
        },
      ],
      decision: {
        question: "Choose one synthetic option",
        options: ["A", "B"],
        recommendation: "A",
      },
      dependency: null,
    },
  };
}

function invokeNote(entry: string, arguments_: string[], input?: string) {
  return Bun.spawnSync([process.execPath, entry, ...arguments_], {
    cwd: tmpdir(),
    env: { PATH: process.env.PATH },
    stdin: input === undefined ? "ignore" : Buffer.from(input),
    stdout: "pipe",
    stderr: "pipe",
    timeout: 10000,
  });
}

function installedNoteCommands(entry: string, root: string) {
  const schema = invokeNote(entry, ["note-schema"]);
  expect(schema.exitCode).toBe(0);
  expect(schema.stderr.toString()).toBe("");
  expect(JSON.parse(schema.stdout.toString()).type).toBe("object");
  const note = noteFor(root);
  const validation = invokeNote(
    entry,
    ["note-validate"],
    JSON.stringify(note, null, 2),
  );
  expect(validation.exitCode).toBe(0);
  expect(validation.stderr.toString()).toBe("");
  expect(JSON.parse(validation.stdout.toString())).toEqual(note);
  installedNoteWrites(entry, root, note);
  for (const [arguments_, input] of [
    [["note-schema", "unexpected"], undefined],
    [["note-validate"], "PRIVATE-INVALID-JSON{"],
    [["note-write"], JSON.stringify(note)],
    [["skill-path", "unexpected"], undefined],
  ] as const) {
    const refusal = invokeNote(entry, [...arguments_], input);
    expect(refusal.exitCode).toBe(1);
    expect(refusal.stdout.toString()).toBe("");
    expect(refusal.stderr.toString()).toContain("agent-handoff:");
    expect(refusal.stderr.toString()).not.toContain("PRIVATE-");
  }
}

function installedNoteWrites(
  entry: string,
  root: string,
  note: ReturnType<typeof noteFor>,
) {
  const directory = join(root, "private note state");
  mkdirSync(directory, { mode: 0o700 });
  chmodSync(directory, 0o700);
  const destination = join(directory, "handoff note.json");
  const write = invokeNote(
    entry,
    ["note-write", destination],
    JSON.stringify(note),
  );
  expect(write.exitCode).toBe(0);
  expect(write.stdout.toString()).toBe("");
  expect(write.stderr.toString()).toBe("");
  expect(JSON.parse(readFileSync(destination, "utf8"))).toEqual(note);
  expect(statSync(destination).mode & 0o777).toBe(0o600);
  const initial = readFileSync(destination, "utf8");
  const inode = statSync(destination).ino;
  const replay = invokeNote(
    entry,
    ["note-write", destination],
    JSON.stringify(note, null, 2),
  );
  expect(replay.exitCode).toBe(0);
  expect(replay.stdout.toString()).toBe("");
  expect(statSync(destination).ino).toBe(inode);
  const changed = { ...note, goal: "A different proposal" };
  const divergent = invokeNote(
    entry,
    ["note-write", destination],
    JSON.stringify(changed),
  );
  expect(divergent.exitCode).toBe(1);
  expect(divergent.stdout.toString()).toBe("");
  expect(divergent.stderr.toString()).not.toContain("PRIVATE-PACKAGED-NOTE");
  expect(readFileSync(destination, "utf8")).toBe(initial);
  const publicDirectory = join(root, "nonprivate note state");
  mkdirSync(publicDirectory);
  chmodSync(publicDirectory, 0o755);
  const unsafe = invokeNote(
    entry,
    ["note-write", join(publicDirectory, "note.json")],
    JSON.stringify(note),
  );
  expect(unsafe.exitCode).toBe(1);
  expect(unsafe.stdout.toString()).toBe("");
  expect(unsafe.stderr.toString()).toContain("private directory");
  expect(existsSync(join(publicDirectory, "note.json"))).toBe(false);
}

test("local tarballs install and run outside the source checkout without workspace links", () => {
  const source = join(import.meta.dir, "..");
  const root = mkdtempSync(join(tmpdir(), "handoff-package-"));
  const variant = nativeVariant(process.platform, process.arch, () =>
    process.report.getReport(),
  );
  try {
    writeFileSync(
      join(root, "package.json"),
      JSON.stringify({
        private: true,
        dependencies: {
          "@sebastienelet/agent-handoff": join(source, "dist/entry.tgz"),
          [`@sebastienelet/agent-handoff-${variant}`]: join(
            source,
            "dist/native.tgz",
          ),
        },
        overrides: {
          [`@sebastienelet/agent-handoff-${variant}`]: join(
            source,
            "dist/native.tgz",
          ),
        },
      }),
    );
    const install = Bun.spawnSync(
      [process.execPath, "install", "--ignore-scripts"],
      {
        cwd: root,
        stdout: "pipe",
        stderr: "pipe",
        timeout: 30000,
      },
    );
    expect(install.stderr.toString()).not.toContain("error:");
    expect(install.exitCode).toBe(0);
    const entry = join(root, "node_modules/.bin/agent-handoff");
    expect(realpathSync(entry).startsWith(realpathSync(root) + "/")).toBe(true);
    const native = join(
      root,
      "node_modules/@sebastienelet",
      `agent-handoff-${variant}`,
    );
    expect(realpathSync(native).startsWith(realpathSync(root) + "/")).toBe(
      true,
    );
    expect(statSync(join(native, "BUILD.json")).isFile()).toBe(true);
    const skill = join(
      root,
      "node_modules/@sebastienelet/agent-handoff/skills/handoff/SKILL.md",
    );
    expect(statSync(skill).isFile()).toBe(true);
    installedNoteCommands(entry, root);
    const companion = invokeNote(entry, ["skill-path"]);
    expect(companion.exitCode).toBe(0);
    expect(companion.stderr.toString()).toBe("");
    expect(companion.stdout.toString()).toBe(`${realpathSync(skill)}\n`);
    const contract = Bun.spawnSync(
      [process.execPath, "test", "bin/agent-handoff.test.ts"],
      {
        cwd: source,
        env: { ...process.env, HANDOFF_TEST_ENTRY: entry },
        stdout: "pipe",
        stderr: "pipe",
        timeout: 30000,
      },
    );
    expect(contract.stderr.toString()).toContain("0 fail");
    expect(contract.exitCode).toBe(0);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}, 60000);
