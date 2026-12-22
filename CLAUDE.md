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

## Requests from the projects

1. The project that finds a gap opens an issue here with `.github/ISSUE_TEMPLATE/capability-request.md`: need, real case,
   expected result. First check `help` and `docs/`: the gap may be a tool nobody found.
2. It is implemented here, as an action of an existing tool when one fits, with an end-to-end test that fails without it
   and its line in `docs/`. If it replaces a script, compare both on copies of real models.
3. It gets a version of the fork and is installed (`rust-blender-mcp install`); the issue is closed with that version.
4. The project uses it and deletes its script. A script stays in a project only when it is specific to that game.

The first one was closing hands without finger bones (`rig action=curl`), from two scripts of iso-editor.

## Workflow

Branch `claude/<topic>` → tests → `/code-review` → PR (body with `## Pruebas`, `## Riesgo`, `## Cómo revertir`).
Commands and traps are in `.claude/notes/index.md`.
