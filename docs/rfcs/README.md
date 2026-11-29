# Requests for Comments (RFCs)

An RFC proposes a larger change and collects feedback before work starts.

## When an RFC is needed

- A new subsystem or crate.
- A public API change that spans crates.
- A new dependency in a core crate (`tessaly_core`, `_ecs`, `_jobs`, `_rhi`,
  `_render`).
- A change to an accepted [ADR](../adr/README.md).

Bug fixes, documentation and work inside an already agreed design do not need one.

## Process

1. Copy [`0000-template.md`](0000-template.md) to `NNNN-short-title.md`, using
   the next free number, and fill it in.
2. Open a pull request with the RFC. Discussion happens on the pull request.
3. After at least 7 days of comment, the project lead accepts, rejects or
   postpones it, with a written reason (see [GOVERNANCE.md](../../GOVERNANCE.md)).
4. An accepted RFC is merged. Its decisions are recorded as ADRs, and its work
   is tracked in issues.
