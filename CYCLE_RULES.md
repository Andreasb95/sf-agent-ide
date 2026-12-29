# Cycle Rules — Bille's IDE Autonomous Improvement Loop

1. Implement **exactly 1** scoped, high-impact improvement per cycle with unit tests.
2. Rotate focus strictly by cycle number:
   - `cycle % 3 == 1`: Native integration of `billes-agent-harness` & `billes-harness-adapter` (streaming, protocol, error handling, contract tests).
   - `cycle % 3 == 2`: Agent-first UI/UX improvements in the IDE.
   - `cycle % 3 == 3`: Rust performance, rendering, latency, or memory optimizations.
3. Work on a dedicated branch (`cycle-<N>-<slug>`) in an isolated workspace.
4. Verify in Windows PowerShell using:
   `cargo check --all-targets; if ($?) { cargo clippy -- -D warnings }; if ($?) { cargo test }`
5. Max 2 fix attempts if verification fails. If it still fails, discard changes and report `status: "rejected"` with the failure reason.
6. If verification passes, commit on the cycle branch and push that branch to the parent local repo so it persists.
