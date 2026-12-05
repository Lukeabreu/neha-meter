import assert from "node:assert/strict";
import { test } from "node:test";

import { downloadPercent, downloadStart, nextDownloadState, runUpdateCheck } from "../src/lib/neha/update.ts";

test("a newer release is an available update", async () => {
  const update = { version: "0.1.7" };
  assert.deepEqual(await runUpdateCheck(async () => update), { status: "available", update });
});

test("no newer release is no update", async () => {
  assert.deepEqual(await runUpdateCheck(async () => null), { status: "none" });
});

test("a check that throws failed, it did not find nothing", async () => {
  const error = new Error("error sending request for url");
  assert.deepEqual(
    await runUpdateCheck(async () => {
      throw error;
    }),
    { status: "failed", error }
  );
});

test("the download percentage follows the chunks", () => {
  let state = nextDownloadState(downloadStart, { event: "Started", data: { contentLength: 200 } });
  assert.equal(downloadPercent(state), 0);
  state = nextDownloadState(state, { event: "Progress", data: { chunkLength: 50 } });
  state = nextDownloadState(state, { event: "Progress", data: { chunkLength: 49 } });
  assert.equal(downloadPercent(state), 49);
  state = nextDownloadState(state, { event: "Finished" });
  assert.equal(downloadPercent(state), 100);
});

test("an unknown size has no percentage until the download ends", () => {
  let state = nextDownloadState(downloadStart, { event: "Started", data: {} });
  state = nextDownloadState(state, { event: "Progress", data: { chunkLength: 50 } });
  assert.equal(downloadPercent(state), null);
  assert.equal(downloadPercent(nextDownloadState(state, { event: "Finished" })), 100);
});
