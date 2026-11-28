# ADR 0002: Rust as the core language

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

The engine needs native performance, full control of memory layout and threading, and a codebase that a community can change safely. An earlier prototype was written in Kotlin on the JVM, which rules out console support and makes predictable frame times hard.

## Decision

The engine core and its tools are written in Rust (edition 2024) on a pinned stable toolchain. C and C++ libraries are used only behind safe Rust wrappers (see ADR 0011 for physics).

## Consequences

Memory safety and data-race freedom catch whole classes of engine bugs at compile time, and Cargo gives contributors a single build. The costs: a smaller pool of experienced engine programmers than C++, longer compile times, and console SDKs that are C/C++ first, so console support needs FFI work.

## Alternatives considered

- C++20: the industry standard with the best console tooling, but memory safety depends on discipline and the build ecosystem is fragmented.
- Kotlin Multiplatform: continues the earlier prototype, but garbage collection and the JVM are a poor fit for AAA frame budgets.
- C#: productive, but rare for a renderer core.
