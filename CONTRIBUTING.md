# Contributing to FFXII Recomp

Thanks for helping. Because this project recompiles a commercial game that none of us own the rights to, a few rules matter more here than in most repositories, and CI enforces the first of them.

## Never commit

- The game executable, VBF archives, extracted assets, saves or screenshots of copyrighted material outside `docs/`.
- Generated lifted code (`generated/`), build trees or logs from your machine.
- Keys, tokens, personal names, email addresses or user paths such as `C:\Users\<name>`.

`release/check_release.py` scans for most of these and runs in CI on every push.

## Reporting a bug

Open an issue with the bug template. Include:

1. The commit you built and whether SwARc has the full patch series from `patches/swarc/`.
2. The exact command line and any `FFXII_*` environment variables.
3. What you saw and what you expected. A save that reproduces it helps, but attach saves only if you are fine sharing them.
4. The tail of the log, especially any `FATAL`, `unimplemented` or import-audit line.

## Making a change

1. Read [AGENTS.md](AGENTS.md). It records the design decisions, the current state, and how each area was verified.
2. Keep enhancements out of generated code. Use manifest hooks, `src/overrides.cpp` or the mod API instead.
3. Do not edit SwARc's `x86/lifted.h`: every generated file depends on it and a change forces a 45 to 60 minute rebuild. Lifter changes go in `patches/swarc/` as a new numbered patch.
4. Run the checks that match the change:
   - Lifter or SSE changes: the integer and SSE oracles (`lift_sse64_test 300` plain, with `RECOMP_SOFT_SSE=1`, and with `LIFT_TEST_LAZY=1`) and SwARc's ctest suite.
   - Mod loader, text or save changes: `mod_index_test`, `text_formats_test`, `save_state_test`.
   - Release or packaging changes: `python -m unittest discover -s release -p 'test_*.py'`.
   - Runtime behavior: a headless, muted run from a save that reaches the field with no `FATAL`.
5. In the pull request, say what you ran and quote the result line. "Builds" and "works" need the log line that shows it. Small pull requests get reviewed first.

## Style

- C++20 for the runtime, generated C++ for lifted code, C for the mod ABI.
- New tools in Rust (or Go) rather than Python when they parse large files or run often.
- Name guest globals in `src/guest_globals.h` and object layouts in `src/guest_types.h` instead of using raw addresses.
- Notes in `analysis/` state what was measured, on which build, and where the log is.

## License

By contributing you agree that your work is released under the [MIT License](LICENSE).
