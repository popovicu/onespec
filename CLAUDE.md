# Working in this repo

OneSpec turns one ISA description (Starlark data) into every downstream
artifact via Bazel. Read `README.md` first.

## Commits

- One idea per commit. Build and tests are green at every commit.
- Keep hand-written changes small (aim for under ~150 changed lines;
  goldens and lockfiles don't count). If a change is bigger, split it.
  `tools/hooks/pre-commit` rejects anything over 200.
- Each commit should be reviewable on its own, in order, by someone reading
  the history commit by commit.
- Commit messages: one line, imperative mood, no trailers.
- Never push. Pushing is the user's call.

## Docs

- Docs describe the present. No history, no "session N", no changelogs:
  git history is the log.
- When code changes, update the doc that describes it in the same commit,
  or delete the stale text.
- Allowed docs: `README.md` (what and how), `onespec/README.md` (using
  each layer), `docs/reference.md` (everything to look up),
  `docs/tutorial.md` (a first ISA, step by step),
  `AGENTS.md` (using OneSpec, for AI agents),
  `DESIGN.md` (decisions and why, edited in place),
  `REVISIT.md` (provisional decisions to come back to), `CLAUDE.md` (this
  file), and one `README.md` per ISA. Nothing else unless agreed.

## Structure

- `//onespec/...` is ISA-agnostic. It never names a specific ISA, field,
  opcode, or register convention. Test: would this still make sense for a
  completely different ISA?
- `//iota-isa/...` uses only OneSpec's public API. It will move to its own
  repository later.
- Framework tests use the shared test ISAs only. Do not create new ad-hoc
  dummy ISAs; extend a shared one instead. `docs/toy` is the tutorial's
  ISA, and only the tutorial uses it.
- Generate as much as possible through Bazel.
- Every change comes with tests.

## Tooling

- `bazel build //...` and `bazel test //...` must pass before every commit.
  Builds run clippy on all Rust, generated code included; tests check
  formatting. `bazel run @rules_rust//:rustfmt` formats the sources.
- Bazel version is pinned in `.bazelversion`.
- RTL tests use Verilator from the Bazel Central Registry, built from
  source on first use (about a minute), and compile its C++ with Bazel's
  C++ toolchain, as any `cc_binary`: no Verilator or make on the host.
