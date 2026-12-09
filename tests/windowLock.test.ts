import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const capabilities = JSON.parse(readFileSync(new URL("../src-tauri/capabilities/default.json", import.meta.url), "utf8"));

test("the main window can disable native resizing when the meter locks", () => {
  assert.ok(capabilities.windows.includes("main"));
  assert.ok(capabilities.permissions.includes("core:window:allow-set-resizable"));
});
