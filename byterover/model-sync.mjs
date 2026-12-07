// model-sync.mjs — keep ByteRover's model aligned with the model hermes uses.
//
// Resolution order (see
// docs/superpowers/specs/2026-12-07-byterover-memory-migration-design.md):
//   1. BYTEROVER_MODEL pin — used as-is, unvalidated.
//   2. hermes's persisted model.default (HERMES_CONFIG_PATH), validated against
//      LiteLLM's /models (exact or /<suffix> match).
//   3. LiteLLM's first exposed model.
//
// Modes:
//   --test   run the self-test table below, exit 0/1
//   --once   one resolve+connect pass, then exit (0 on success or skip,
//            non-zero on a thrown error)
//   (none)   watch: immediate pass, then every 30 s; never exits on errors
//
// Env: LLM_BASE_URL, LITELLM_MASTER_KEY, BYTEROVER_MODEL (optional pin),
//      HERMES_CONFIG_PATH (default /hermes-data/config.yaml).

import { readFileSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { spawnSync } from "node:child_process";

// ---------------------------------------------------------------- self-test

function selfTest() {
  let failures = 0;
  const test = (name, fn) => {
    try {
      fn();
      console.log(`PASS ${name}`);
    } catch (e) {
      failures += 1;
      console.log(`FAIL ${name} — ${e.message}`);
    }
  };
  const eq = (actual, expected, what) => {
    if (JSON.stringify(actual) !== JSON.stringify(expected)) {
      throw new Error(`${what}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
    }
  };
  const reasonIncludes = (reason, needle) => {
    if (typeof reason !== "string" || !reason.includes(needle)) {
      throw new Error(`reason should contain "${needle}", got ${JSON.stringify(reason)}`);
    }
  };

  // parseHermesDefault(text): string | null
  test("parse: quoted default", () =>
    eq(parseHermesDefault('model:\n  default: "foo"\n'), "foo", "result"));
  test("parse: ignores comments and other sections", () =>
    eq(parseHermesDefault('model:\n  # default: "bar"\n  default: "foo"\nskin:\n  default: "baz"\n'), "foo", "result"));
  test("parse: unquoted default", () =>
    eq(parseHermesDefault("model:\n  default: foo\n"), "foo", "result"));
  test("parse: no default in model block", () =>
    eq(parseHermesDefault('model:\n  persist_switch_by_default: true\nother:\n  default: "x"\n'), null, "result"));
  test("parse: empty text", () => eq(parseHermesDefault(""), null, "result"));
  test("parse: single-quoted default", () =>
    eq(parseHermesDefault("model:\n  default: 'foo'\n"), "foo", "result"));

  // resolveModel(pin, hermesDefault, models): { model, reason }
  test("resolve: pin wins over everything", () => {
    const r = resolveModel("p", "m1", ["m1"]);
    eq(r.model, "p", "model");
    reasonIncludes(r.reason, "pin");
  });
  test("resolve: hermes default exact", () => {
    const r = resolveModel("", "m1", ["m1", "m2"]);
    eq(r.model, "m1", "model");
    reasonIncludes(r.reason, "exact");
  });
  test("resolve: hermes default suffix", () => {
    const r = resolveModel("", "m2", ["omlx/m2", "m1"]);
    eq(r.model, "omlx/m2", "model");
    reasonIncludes(r.reason, "suffix");
  });
  test("resolve: unknown default falls back to first", () => {
    const r = resolveModel("", "zzz", ["m1"]);
    eq(r.model, "m1", "model");
    reasonIncludes(r.reason, "fallback");
  });
  test("resolve: no hermes default uses first", () => {
    const r = resolveModel("", null, ["m1"]);
    eq(r.model, "m1", "model");
    reasonIncludes(r.reason, "first");
  });
  test("resolve: no models skips", () => {
    const r = resolveModel("", "m1", []);
    eq(r.model, null, "model");
    reasonIncludes(r.reason, "no models");
  });
  test("resolve: pin works without models", () => {
    const r = resolveModel("p", null, []);
    eq(r.model, "p", "model");
    reasonIncludes(r.reason, "pin");
  });

  // readSeedActiveModel(providersPath): string | undefined
  const fx = mkdtempSync(tmpdir() + "/model-sync-");
  writeFileSync(fx + "/valid.json", JSON.stringify({ activeProvider: "openai-compatible", providers: { "openai-compatible": { activeModel: "m1" } } }));
  writeFileSync(fx + "/other.json", JSON.stringify({ activeProvider: "elsewhere", providers: { "openai-compatible": { activeModel: "m1" } } }));
  writeFileSync(fx + "/broken.json", "not json{");
  test("seed: reads activeModel from providers.json", () => eq(readSeedActiveModel(fx + "/valid.json"), "m1", "result"));
  test("seed: broken json -> undefined", () => eq(readSeedActiveModel(fx + "/broken.json"), undefined, "result"));
  test("seed: missing file -> undefined", () => eq(readSeedActiveModel(fx + "/nope.json"), undefined, "result"));
  test("seed: unknown activeProvider -> undefined", () => eq(readSeedActiveModel(fx + "/other.json"), undefined, "result"));

  // contextNote(prevHermesDefault, nextHermesDefault, model, reason): string | null
  test("note: null when hermes default is unchanged", () => eq(contextNote("A", "A", "m", "r"), null, "result"));
  test("note: first-seen phrasing", () => {
    const n = contextNote(undefined, "Qwen4", "Qwen4", "exact");
    if (typeof n !== "string" || !n.includes("first seen") || !n.includes("stays")) throw new Error(`bad note: ${JSON.stringify(n)}`);
  });
  test("note: changed phrasing", () => {
    const n = contextNote("A", "B", "B", "fallback");
    if (typeof n !== "string" || !n.includes("changed") || !n.includes("stays")) throw new Error(`bad note: ${JSON.stringify(n)}`);
  });

  // connect(baseUrl, apiKey, model, spawnImpl): throws on non-zero exit or spawn error
  test("connect: success does not throw", () => { connect("u", "k", "m", () => ({ status: 0 })); });
  test("connect: failure quotes status and CLI stderr", () => {
    try {
      connect("u", "k", "m", () => ({ status: 1, stderr: "CLI said boom" }));
    } catch (e) {
      if (!/status 1/.test(e.message) || !e.message.includes("boom")) throw new Error(`bad error: ${e.message}`);
      return;
    }
    throw new Error("connect did not throw");
  });
  test("connect: spawn error propagates", () => {
    try {
      connect("u", "k", "m", () => ({ error: new Error("no such file") }));
    } catch (e) {
      if (!e.message.includes("no such file")) throw new Error(`bad error: ${e.message}`);
      return;
    }
    throw new Error("connect did not throw");
  });

  rmSync(fx, { recursive: true, force: true });

  console.log(failures === 0 ? "\nall self-tests passed" : `\n${failures} self-test failure(s)`);
  return failures === 0 ? 0 : 1;
}

// -------------------------------------------------------- production code

function parseHermesDefault(text) {
  if (typeof text !== "string") return null;
  let inModel = false;
  for (const line of text.split("\n")) {
    if (/^model:\s*(#.*)?$/.test(line)) {
      inModel = true;
      continue;
    }
    if (/^[^\s#]/.test(line)) {
      inModel = false; // any other top-level line ends the model block
      continue;
    }
    if (!inModel) continue;
    // `hermes config set` writes `  default: "value"`; accept both quote styles.
    const m = line.match(/^\s+default:\s*(.*)$/);
    if (m) {
      let v = m[1].trim();
      if (
        (v.startsWith('"') && v.endsWith('"') && v.length >= 2) ||
        (v.startsWith("'") && v.endsWith("'") && v.length >= 2)
      ) {
        v = v.slice(1, -1);
      }
      return v;
    }
  }
  return null;
}

async function fetchModels(baseUrl, apiKey) {
  try {
    const res = await fetch(`${String(baseUrl).replace(/\/+$/, "")}/models`, {
      headers: { Authorization: `Bearer ${apiKey}` },
      signal: AbortSignal.timeout(10000),
    });
    if (!res.ok) return [];
    const body = await res.json();
    return Array.isArray(body?.data)
      ? body.data.map((m) => m?.id).filter((id) => typeof id === "string" && id)
      : [];
  } catch {
    return []; // unreachable LiteLLM counts as "no models yet"; the watcher retries
  }
}

function resolveModel(pin, hermesDefault, models) {
  if (pin) return { model: pin, reason: "pin: BYTEROVER_MODEL is set and used as-is" };
  if (models.length === 0) return { model: null, reason: "no models exposed by LiteLLM yet" };
  if (hermesDefault) {
    if (models.includes(hermesDefault)) {
      return { model: hermesDefault, reason: "hermes default is exposed by LiteLLM (exact)" };
    }
    const suffixed = models.find((m) => m.endsWith("/" + hermesDefault));
    if (suffixed) {
      return { model: suffixed, reason: "hermes default matched a LiteLLM model by suffix" };
    }
    return {
      model: models[0],
      reason: `hermes default "${hermesDefault}" is not exposed by LiteLLM; fallback to the first model`,
    };
  }
  return { model: models[0], reason: "no hermes default readable; using the first LiteLLM model" };
}

// The daemon's current active model, so a restart does not reconnect when
// nothing changed. undefined when unreadable (fresh install, corruption).
function readSeedActiveModel(providersPath) {
  try {
    const p = JSON.parse(readFileSync(providersPath, "utf8"));
    const active = p?.providers?.[p?.activeProvider]?.activeModel;
    return typeof active === "string" && active ? active : undefined;
  } catch {
    return undefined;
  }
}

// One-line note for when the resolution inputs moved but the resolved model
// did not — fallbacks were otherwise silent. null when nothing moved.
function contextNote(prevHermesDefault, nextHermesDefault, model, reason) {
  if (prevHermesDefault === nextHermesDefault) return null;
  const what =
    prevHermesDefault === undefined
      ? `hermes default first seen: ${JSON.stringify(nextHermesDefault)}`
      : `hermes default changed: ${JSON.stringify(prevHermesDefault)} -> ${JSON.stringify(nextHermesDefault)}`;
  return `${what}; resolved model stays ${JSON.stringify(model)} (${reason})`;
}

function connect(baseUrl, apiKey, model, spawnImpl = spawnSync) {
  const r = spawnImpl(
    "brv",
    ["providers", "connect", "openai-compatible", "--base-url", baseUrl, "--api-key", apiKey, "--model", model],
    // stderr is piped so failures can quote it; stdout stays inherited (container logs).
    { cwd: "/opt/data/byterover", stdio: ["ignore", "inherit", "pipe"], timeout: 120000 },
  );
  if (r.error) throw r.error;
  if (r.status !== 0) {
    const detail = r.stderr ? Buffer.from(r.stderr).toString().trim() : "";
    throw new Error(`brv providers connect exited with status ${r.status}${detail ? `: ${detail.slice(-400)}` : ""}`);
  }
}

// --------------------------------------------------------------------- main

const HERMES_CONFIG_PATH = process.env.HERMES_CONFIG_PATH || "/hermes-data/config.yaml";
const SEED_PROVIDERS_PATH = `${process.env.HOME || "/opt/data/home"}/.config/brv/providers.json`;
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const log = (msg) => console.error(`model-sync: ${msg}`);

async function pass(state) {
  const pin = (process.env.BYTEROVER_MODEL || "").trim();
  let hermesDefault = null;
  try {
    hermesDefault = parseHermesDefault(readFileSync(HERMES_CONFIG_PATH, "utf8"));
    if (hermesDefault === null) {
      // A null can be a torn write (hermes rewriting the file); retry once
      // before treating it as "no default".
      await sleep(250);
      hermesDefault = parseHermesDefault(readFileSync(HERMES_CONFIG_PATH, "utf8"));
    }
  } catch (e) {
    if (!state.configUnreadableLogged) {
      log(`cannot read hermes config at ${HERMES_CONFIG_PATH}: ${e.message}; falling back to LiteLLM's model list`);
      state.configUnreadableLogged = true;
    }
  }
  const baseUrl = process.env.LLM_BASE_URL;
  const apiKey = process.env.LITELLM_MASTER_KEY;
  const models = await fetchModels(baseUrl, apiKey);
  const { model, reason } = resolveModel(pin, hermesDefault, models);
  if (!model) {
    if (!state.noModelsLogged) {
      log("no models exposed by LiteLLM yet; will retry");
      state.noModelsLogged = true;
    }
    return;
  }
  state.noModelsLogged = false;
  if (model === state.lastConnected) {
    const note = contextNote(state.lastHermesDefaultSeen, hermesDefault, model, reason);
    if (note) log(note);
    state.lastHermesDefaultSeen = hermesDefault;
    return;
  }
  if (state.lastConnected === undefined) {
    log(`resolved model "${model}" (${reason}); connecting`);
  } else {
    log(`desired model changed: "${state.lastConnected}" -> "${model}" (${reason}); reconnecting`);
  }
  connect(baseUrl, apiKey, model);
  state.lastConnected = model;
  state.lastHermesDefaultSeen = hermesDefault;
}

async function main() {
  const state = {
    lastConnected: readSeedActiveModel(SEED_PROVIDERS_PATH),
    noModelsLogged: false,
    configUnreadableLogged: false,
    lastHermesDefaultSeen: undefined,
  };
  if (process.argv.slice(2).includes("--once")) {
    await pass(state); // a thrown error exits non-zero via the catch below
    return;
  }
  // Watch mode: an immediate pass, then every 30 s. Sequential on purpose —
  // `connect` can take up to 120 s, and an overlapping tick would race it.
  // A failed tick never kills the loop; the next one retries.
  for (;;) {
    try {
      await pass(state);
    } catch (e) {
      log(`pass failed: ${e.message}; will retry`);
    }
    await new Promise((resolve) => setTimeout(resolve, 30000));
  }
}

if (process.argv.slice(2).includes("--test")) {
  process.exit(selfTest());
}
main().catch((e) => {
  log(`fatal: ${e.message}`);
  process.exit(1);
});
