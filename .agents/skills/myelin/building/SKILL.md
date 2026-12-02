---
name: building
description: >
  Spec-Driven Development (spec-kit) and incremental Rust porting/building
  (rust-anything). Auto-activates when building new features, greenfield apps,
  porting to Rust, or handling ambiguous implementation requests.
---

# Building & Rust Engineering

**Trigger:** Activate when starting a new build, greenfield project, Rust port, or ambiguous feature request. Skip for small, unambiguous bug fixes (`surgical-patch`).

## 4-Stage Build Flow (`spec-kit.md`)
1. **Specify:** Lock what the user wants built, who uses it, explicit `In-Scope` / `Out-of-Scope` boundaries, and testable acceptance criteria *before* writing code.
2. **Plan:** Define minimal architecture, data flow, and tech stack (`ponytail` rules apply: reuse existing patterns, stdlib/native first).
3. **Tasks:** Break into atomic stages with disjoint `OWNS:` paths and `GATES:` (hand off to `harness-execution/` for multi-file builds).
4. **Implement:** Build stage-by-stage with `ponytail` (`<=100`-line modules) and `cybersecurity/` pre-flight checks.

## Incremental Rust Porting (`rust-anything.md`)
When writing or porting apps to Rust for speed and zero dependency bloat: record the original baseline behavior first, port one module at a time in pure `std` Rust (where practical), and verify output/exit-code parity at every step.
