# Shell Shockers Rust — Vault

Notes and context for building a fast desktop Rust client that speaks the live Shell Shockers protocol.

## Start here

- [[Project Context]] — goal, rules, repo layout, how to run
- [[Architecture]] — Rust modules and data flow
- [[Network Protocol]] — endpoints, packet encoding, opcode and packet layouts
- [[Wire Captures]] — what was observed from live traffic
- [[Roadmap]] — milestones and next steps
- [[2026-12-16]] — session log

## Quick links

- Repo root: `README.md`, `AGENTS.md`
- Rust crate: `Cargo.toml`, `src/`
- Analysis tools: `tools/capture_web.py`, `tools/show_capture.py`, `tools/get_session.py`
- Raw captures and guest session: `analysis/` (ignored by git; may contain session data)
