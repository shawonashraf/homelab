#!/usr/bin/env node
// One-shot importer: ByteRover context tree -> Honcho conclusions.
//
// Walks the canonical ByteRover memory entries (plain .md leaves; the _index,
// context, .abstract and .overview derivatives are duplicates by construction
// and are skipped), and creates each one as a Honcho conclusion in a dedicated
// `byterover-import` session (observer = the AI peer, observed = the user).
// Rerunnable: a state file keyed by path + content sha256 skips unchanged
// entries; changed entries are imported again as new conclusions.
//
// Usage:
//   node honcho/migrate-byterover.mjs [--dry-run] [--url URL] [--tree DIR]
//                                     [--state FILE] [--workspace NAME]
//                                     [--peer NAME] [--ai-peer NAME]
//
// Runbook and defaults: docs/honcho.md. Zero dependencies; Node >= 18.

import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { basename, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = fileURLToPath(new URL(".", import.meta.url));
const REPO_ROOT = join(SCRIPT_DIR, "..");
const IMPORT_SESSION = "byterover-import";
const MAX_CONCLUSION_CHARS = 65535; // honcho ConclusionCreate.content limit
const BATCH_SIZE = 10;

const USAGE = `usage: node honcho/migrate-byterover.mjs [options]

  --dry-run            list what would import; no API calls, no state writes
  --url URL            honcho API base (default http://127.0.0.1:8000)
  --tree DIR           byterover context tree root
                       (default <repo>/data/byterover/tree/.brv/context-tree)
  --state FILE         idempotence state file
                       (default <repo>/data/honcho-migration-state.json)
  --workspace NAME     honcho workspace (default hermes)
  --peer NAME          user peer; defaults to HONCHO_PEER_NAME from .env
  --ai-peer NAME       AI peer (default hermes)
`;

function parseArgs(argv) {
  const opts = {
    dryRun: false,
    url: "http://127.0.0.1:8000",
    tree: join(REPO_ROOT, "data", "byterover", "tree", ".brv", "context-tree"),
    state: join(REPO_ROOT, "data", "honcho-migration-state.json"),
    workspace: "hermes",
    aiPeer: "hermes",
    peer: null,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const value = () => {
      const v = argv[++i];
      if (v === undefined) throw new Error(`missing value for ${arg}`);
      return v;
    };
    switch (arg) {
      case "--dry-run":
        opts.dryRun = true;
        break;
      case "--url":
        opts.url = value().replace(/\/+$/, "");
        break;
      case "--tree":
        opts.tree = value();
        break;
      case "--state":
        opts.state = value();
        break;
      case "--workspace":
        opts.workspace = value();
        break;
      case "--peer":
        opts.peer = value();
        break;
      case "--ai-peer":
        opts.aiPeer = value();
        break;
      case "-h":
      case "--help":
        process.stdout.write(USAGE);
        process.exit(0);
        break;
      default:
        throw new Error(`unknown argument: ${arg}\n\n${USAGE}`);
    }
  }
  if (!opts.peer) {
    opts.peer = readEnvValue("HONCHO_PEER_NAME");
    if (!opts.peer) {
      throw new Error(
        "no user peer: pass --peer NAME or set HONCHO_PEER_NAME in .env",
      );
    }
  }
  return opts;
}

// Minimal KEY=VALUE reader for the repo .env (gitignored; never committed).
function readEnvValue(key) {
  const path = join(REPO_ROOT, ".env");
  if (!existsSync(path)) return null;
  const pattern = new RegExp(`^\\s*(?:export\\s+)?${key}\\s*=\\s*(.*)$`);
  for (const line of readFileSync(path, "utf8").split("\n")) {
    const m = line.match(pattern);
    if (m) return unquote(m[1].trim());
  }
  return null;
}

function unquote(v) {
  if (
    (v.startsWith('"') && v.endsWith('"') && v.length >= 2) ||
    (v.startsWith("'") && v.endsWith("'") && v.length >= 2)
  ) {
    return v.slice(1, -1);
  }
  return v;
}

// Canonical memory entries: plain .md leaves. _index.md / context.md are
// condensed summaries and .abstract.md / .overview.md are derivatives of the
// same content; importing them would duplicate every memory in search.
function isExcluded(name) {
  return (
    name === "_index.md" ||
    name === "context.md" ||
    name.endsWith(".abstract.md") ||
    name.endsWith(".overview.md")
  );
}

function walkMd(dir, out = []) {
  for (const name of readdirSync(dir).sort()) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walkMd(path, out);
    else if (name.endsWith(".md") && !isExcluded(name)) out.push(path);
  }
  return out;
}

// Line-based frontmatter parse (title/summary are single-line values; no YAML
// dependency). Body is everything after the closing --- delimiter.
function parseFrontmatter(text) {
  const lines = text.split("\n");
  if (lines[0].trim() !== "---") return { meta: {}, body: text.trim() };
  let end = -1;
  for (let i = 1; i < lines.length; i++) {
    if (lines[i].trim() === "---") {
      end = i;
      break;
    }
  }
  if (end === -1) return { meta: {}, body: text.trim() };
  const meta = {};
  for (const line of lines.slice(1, end)) {
    const m = line.match(/^([A-Za-z_][\w-]*):\s*(.*)$/);
    if (m) meta[m[1]] = unquote(m[2].trim());
  }
  return { meta, body: lines.slice(end + 1).join("\n").trim() };
}

function slugFromFile(relPath) {
  return basename(relPath, ".md").replace(/[^A-Za-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
}

function buildContent(meta, body, relPath) {
  const title = meta.title || slugFromFile(relPath);
  const parts = [`# ${title}`];
  if (meta.summary) parts.push(meta.summary);
  if (body) parts.push(body);
  parts.push(
    `---\nImported from the ByteRover memory tree on 2026-12-08: ${relPath}`,
  );
  return parts.join("\n\n");
}

function loadState(path) {
  if (!existsSync(path)) return {};
  try {
    const parsed = JSON.parse(readFileSync(path, "utf8"));
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    throw new Error(`state file is not valid JSON: ${path}`);
  }
}

function saveState(path, state) {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, JSON.stringify(state, null, 2) + "\n");
}

async function api(opts, method, path, body, { tolerateConflict = false } = {}) {
  const url = `${opts.url}/v3${path}`;
  const res = await fetch(url, {
    method,
    headers: body === undefined ? {} : { "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  if (!res.ok && !(tolerateConflict && res.status === 409)) {
    throw new Error(`${method} ${url} -> HTTP ${res.status}: ${text.slice(0, 500)}`);
  }
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    json = null;
  }
  return { status: res.status, json };
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));

  if (!existsSync(opts.tree)) {
    throw new Error(`memory tree not found: ${opts.tree}`);
  }
  const files = walkMd(opts.tree);
  const entries = [];
  for (const file of files) {
    const relPath = relative(opts.tree, file).split("\\").join("/");
    const { meta, body } = parseFrontmatter(readFileSync(file, "utf8"));
    const content = buildContent(meta, body, relPath);
    if (content.length > MAX_CONCLUSION_CHARS) {
      console.warn(
        `warning: skipping ${relPath} (${content.length} chars > ${MAX_CONCLUSION_CHARS}); ` +
          `honcho refuses oversized conclusions`,
      );
      continue;
    }
    entries.push({
      relPath,
      title: meta.title || slugFromFile(relPath),
      content,
      sha256: createHash("sha256").update(content).digest("hex"),
    });
  }
  console.log(`selected ${entries.length} memory entries from ${opts.tree}`);

  if (opts.dryRun) {
    for (const e of entries) {
      console.log(`[dry-run] ${e.relPath} — ${e.title} (${e.content.length} chars)`);
    }
    console.log(`would import ${entries.length} conclusions`);
    return;
  }

  const state = loadState(opts.state);
  const todo = [];
  let skipped = 0;
  for (const e of entries) {
    const prev = state[e.relPath];
    if (prev && prev.sha256 === e.sha256) {
      skipped++;
      continue;
    }
    if (prev) {
      console.log(
        `note: ${e.relPath} changed since the last import; the old conclusion stays, ` +
          `a new one is created`,
      );
    }
    todo.push(e);
  }
  if (todo.length === 0) {
    console.log(`created 0, skipped ${skipped}, failed 0`);
    return;
  }

  const ws = encodeURIComponent(opts.workspace);
  let created = 0;
  let failed = 0;
  let peerId;
  let aiPeerId;
  let sessionId;
  try {
    // Get-or-create: 409 means it already exists; the id we sent is the key.
    await api(opts, "POST", "/workspaces", { id: opts.workspace }, { tolerateConflict: true });
    const peerRes = await api(
      opts,
      "POST",
      `/workspaces/${ws}/peers`,
      { id: opts.peer },
      { tolerateConflict: true },
    );
    peerId = peerRes.json?.id ?? opts.peer;
    const aiRes = await api(
      opts,
      "POST",
      `/workspaces/${ws}/peers`,
      { id: opts.aiPeer },
      { tolerateConflict: true },
    );
    aiPeerId = aiRes.json?.id ?? opts.aiPeer;
    const sessionRes = await api(
      opts,
      "POST",
      `/workspaces/${ws}/sessions`,
      { id: IMPORT_SESSION },
      { tolerateConflict: true },
    );
    sessionId = sessionRes.json?.id ?? IMPORT_SESSION;
  } catch (err) {
    // The summary line is this script's contract; print it even when the
    // setup phase itself failed, then exit non-zero.
    console.error(`error: ${err.message}`);
    console.log(`created 0, skipped ${skipped}, failed ${todo.length}`);
    process.exitCode = 1;
    return;
  }
  for (let i = 0; i < todo.length; i += BATCH_SIZE) {
    const batch = todo.slice(i, i + BATCH_SIZE);
    try {
      const res = await api(opts, "POST", `/workspaces/${ws}/conclusions`, {
        conclusions: batch.map((e) => ({
          content: e.content,
          observer_id: aiPeerId,
          observed_id: peerId,
          session_id: sessionId,
        })),
      });
      const items = Array.isArray(res.json) ? res.json : [];
      batch.forEach((e, j) => {
        const item = items[j];
        state[e.relPath] = {
          sha256: e.sha256,
          conclusion_id: item && item.content === e.content ? item.id : null,
        };
        created++;
      });
      saveState(opts.state, state);
      console.log(`imported ${Math.min(i + BATCH_SIZE, todo.length)}/${todo.length}`);
    } catch (err) {
      failed += batch.length;
      console.error(`batch starting at ${i} failed: ${err.message}`);
    }
  }

  console.log(`created ${created}, skipped ${skipped}, failed ${failed}`);
  if (failed > 0) process.exitCode = 1;
}

main().catch((err) => {
  console.error(`error: ${err.message}`);
  process.exit(1);
});