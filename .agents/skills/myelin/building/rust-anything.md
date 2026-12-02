# Rust-Anything — Incremental Rust Porting & Behavior Parity

**Trigger:** Activate when building new CLI/backend tools in Rust or porting slow/bloated Python, JS/TS, Go, C, Ruby, Java, or shell code into fast, minimal-dependency Rust.

## 3 Modes
1. **Hot-path speedup (`go`):** Profile first (`rust-anything profile` or native profiler) before porting. Don't port a tiny function called once if FFI overhead exceeds its work — batch hot loops across cores instead.
2. **Incremental port (1 unit at a time):** `analyze` -> `bridge --end-state <replace|bindings|scaffold>` -> `record` baseline cases -> port in `src/port.rs` -> `diff` -> `bench` -> `gate`.
   - **Bug parity first:** Port known bugs as-is; fix bugs in a separate change *after* `gate` passes.
3. **New Rust app (spec-first):** Lock user-approved test cases first, then implement until every case passes.

## Rust Hygiene Rules
- **Pure `std` first (`ponytail`):** Prefer pure Rust `std` (`std::fs`, `std::process`, `std::io`) with zero external crates when practical; use `indexmap` only when key order reaches output.
- **No `unsafe`:** Avoid `unsafe`. If truly required, isolate minimally with a `// SAFETY:` comment.
- **Lints & errors:** Use `#[expect(lint, reason = "...")]` instead of `#[allow]`. Never `.unwrap()` on untrusted input (`A10:2025` fail-closed error handling).
- **Module size:** Keep units `<=100` lines where practical and verify output/exit-code parity at every step.
