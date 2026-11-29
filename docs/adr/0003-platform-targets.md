# ADR 0003: Platform targets for 1.0

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Supporting too few platforms limits adoption; supporting too many early slows everything down. Console SDKs are under NDA and cannot be part of an open-source repository.

## Decision

Version 1.0 targets Windows, Linux, macOS, Android and iOS. Windows, Linux and Android come first (M0 to M2), macOS and iOS with the Metal backend (M6). Consoles come after 1.0 as separately distributed platform plugins, as other open-source engines do.

## Consequences

Every core crate must build for all five targets; platform-specific code stays in `tessaly_platform` and the RHI backends. The web (WebGPU) is not a 1.0 target and can be added later as another backend.

## Alternatives considered

- Desktop only at first: the fastest path to high-end rendering, but drops the mobile focus of the earlier prototype.
- Including the web: attracts users, but WebGPU lacks features the renderer relies on.
