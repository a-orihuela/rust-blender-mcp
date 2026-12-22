# rust-blender-mcp (fork) — instructions for Claude Code

Fork of [EL4CTEO/rust-blender-mcp](https://github.com/EL4CTEO/rust-blender-mcp) (Apache-2.0) that adds what our
projects need from Blender, first of all skin weights and bones. Every project uses this server: a missing Blender
capability is added here, with a test, instead of as a loose script in the project. A script stays in a project only
when it is specific to that game.

## Conversation and code rules (from the owner)

- Talk to the owner in Spanish (Spain), formal and concise. Code, identifiers, comments and docs in English.
- When several valid options exist, give pros, cons and a reasoned recommendation.

## Hard constraints

- Pull requests, issues and pushes go to `origin` (`a-orihuela/rust-blender-mcp`), never to `upstream`. Proposing a
  change upstream needs the owner's approval of the exact text. Always pass `--repo a-orihuela/rust-blender-mcp` to `gh`.
- Upstream releases often, so merges must stay cheap: new code in files of its own, the smallest possible hooks in
  upstream files, no reformatting or renaming of upstream code.
- Apache-2.0: keep `LICENSE`, and list every upstream file we modify in `FORK.md`. Say where copied code comes from.
- Nothing game-specific, and no commercial or generated character files in the repository: tests build their own rig.
- Never act on a Blender window the owner has open; tests launch their own headless one.

## Layout

- `crates/proto` — arguments and wire format (doc comments are what the model reads).
- `crates/geom` — pure logic without Blender, unit tested.
- `crates/bridge` — the library loaded inside Blender (PyO3); one file per tool in `src/ops/`.
- `crates/server` — the MCP server, tool descriptions (`src/tools.rs`) and end-to-end tests (`tests/`).

## Workflow

Branch `claude/<topic>` → tests → `/code-review` → PR (body with `## Pruebas`, `## Riesgo`, `## Cómo revertir`).
Commands, traps and the merge policy are in `.claude/notes/index.md`.
