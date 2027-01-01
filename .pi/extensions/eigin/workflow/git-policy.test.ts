/** Exercise the project's Git command rules without running Git or changing any refs. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const config = new URL("../../guardrails.json", import.meta.url);
const { permissionGate } = JSON.parse(readFileSync(config, "utf8"));

function decision(command: string) {
  const matches = ({ pattern, regex }: { pattern: string; regex: boolean }) =>
    regex ? new RegExp(pattern).test(command) : command.includes(pattern);
  if (permissionGate.autoDenyPatterns.some(matches)) return "deny";
  if (permissionGate.requireConfirmation && permissionGate.patterns.some(matches)) return "confirm";
  return "pass";
}

test("ask the operator to verify the merge destination", () => {
  for (const command of ["git merge origin/main", "git merge --no-edit main", "git -C tree merge topic"]) {
    assert.equal(decision(command), "confirm", command);
  }
});

test("allow inspection and ordinary conflict resolution", () => {
  for (const command of ["git merge-base HEAD origin/main", "git add file", "git commit", "git push origin topic"]) {
    assert.equal(decision(command), "pass", command);
  }
});

test("keep destructive commands blocked", () => {
  for (const command of [
    "git merge --abort",
    "git merge --quit",
    "git reset --hard",
    "git -C tree rebase main",
    "git push --force-with-lease origin topic",
    "git branch -D topic",
  ]) {
    assert.equal(decision(command), "deny", command);
  }
});
