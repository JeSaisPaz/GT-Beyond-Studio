# Library Log

Outside-source protocol for GT Beyond Studio (mirrors the GT-PC-dev Librarian protocol): every
outside fact is checked for AI-use policy BEFORE use, and the check is recorded here with date,
source and verdict. Format facts come from the owner's files, our own RE, and allowed sources.

**Standing boundary (2026-12-27, round 4)**: the owner overrode the project's AI-restriction rule;
Main does not read, run or copy sources whose terms prohibit AI use (PDTools, GTAdhocToolchain,
GTSpecDB, GTToolsSharp and similar) — see `[[01 - Decisions]]` round 4. Sources below are the
allowed ones used so far.

## Entries

### 2026-12-27 — Cloudflare R2 / Workers upload limits
- Question: may a single upload above 100 MB be refused? (design §8 [open])
- Sources: Cloudflare R2 docs "Upload objects" (developers.cloudflare.com/r2/objects/upload-objects/),
  fast.io "Cloudflare R2 Limits" and "Cloudflare Upload Limit" summaries, r/CloudFlare "Max upload size".
- AI-use policy: public documentation and community answers; no AI-restriction found.
- Answer: single request 100 MB on Free/Pro (Workers Paid 100 MB, Business 200 MB); above ~100 MiB
  use multipart (parts ≥ 5 MiB) or presigned S3 URLs which bypass Worker request limits.
- Used in: `[[02 - Ground Truth 0.3.0]]`, `[[14 - Plan M4 - Publish and Release]]`.

### 2026-12-27 — node.js distribution
- Source: nodejs.org dist v22.14.0 linux-x64 tarball (installed to `~/.local` for GTTS compiler runs).
- AI-use policy: nodejs.org public downloads; no AI-restriction. Licence: MIT (node), typescript: Apache-2.0.
- Used in: M0 verification of `gtmod check` delegation.

### 2026-12-27 — GT-PSP-Decomp / GT-Beyond / GT-PC-dev repositories
- Source: the owner's own GitHub repositories (JeSaisPaz), cloned locally for verification.
- AI-use policy: own project, public repos MIT-licensed / LicenseRef-MITNC-1.0.
- Used in: all `[[02 - Ground Truth 0.3.0]]` verified facts.

### 2026-12-27 — rmcp (Rust MCP SDK)
- Question: which SDK for `gtstudio mcp` (design §5)?
- Source: crates.io `rmcp` 3.17.0, repository github.com/modelcontextprotocol/rust-sdk (official Rust
  SDK for MCP, spec 2026-07-28); crate LICENSE Apache-2.0 (crates.io metadata + crate file).
- AI-use policy: Apache-2.0, no AI-restriction found in crate metadata/README.
- Answer: use rmcp with lean features (`default-features = false`, `base64`, `macros`, `server`,
  `transport-io`, `schemars`; no chrono per RUSTSEC-2026-0543). Hand-rolled JSON-RPC rejected:
  real assistants connect and protocol compliance matters.
- Used in: `apps/gtstudio/src/mcp.rs` (M1 MCP server, verified end-to-end).
