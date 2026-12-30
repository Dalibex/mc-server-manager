# Contributing

Thank you for helping. This guide applies to every change, from the maintainer or from a fork. Everyone who takes part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

Write issues, pull requests, commits and code in English.

## Report a problem or an idea

Search the [open issues](https://github.com/Dalibex/mc-server-manager/issues) first. If yours is new, choose the template that fits:

| Template | Use it for |
| --- | --- |
| Feature request | Something new that the app can do |
| Bug report | Something that does not work |
| Task | Technical work that does not change what the app does |
| Documentation | A mistake or a gap in the documentation |

Report a vulnerability in private, as [SECURITY.md](SECURITY.md) explains.

## Before you write code

Comment on the issue and wait for an answer from the maintainer. A new feature needs an agreement about how it looks and works. Small fixes do not need one.

Mods and modpacks are out of scope. Read [the design](docs/design.md) to learn what the app does and why.

## Set up the project

You need [Rust](https://rustup.rs), Node.js 24, [pnpm](https://pnpm.io) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```sh
pnpm install
pnpm tauri dev
```

The window reloads when you change the interface. Tauri compiles and opens the app again when you change the Rust code.

## Make a change

1. Create a branch from an up-to-date `main`, with the name `<type>/<issue>-<short-name>`. For example, `feat/12-start-server`.
2. Make small commits that follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/). For example, `feat(core): stop a server`.
3. Run the checks:

   ```sh
   pnpm test
   pnpm build
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   ```

4. Open a pull request to `main` and complete its template.

These are the types for branches, commits and pull request titles:

| Type | Use |
| --- | --- |
| `feat` | New behavior |
| `fix` | A bug fix |
| `docs` | Documentation |
| `refactor` | A code change with the same behavior |
| `perf` | A speed or memory improvement |
| `test` | Tests |
| `build` | Dependencies and the build system |
| `ci` | GitHub workflows |
| `chore` | Other maintenance |

The scope is optional. Use `core`, `ui`, `docker`, `windows` or `linux`.

## What a good change has

- It solves one issue.
- It works on Windows and on Linux. Say which one you could not test.
- It works with Docker and without Docker, or the issue says that only one applies.
- Its texts are in `src/locales/en.json` and `src/locales/es.json`. A test compares both files.
- Its logic is in `crates/core`, with tests. `src-tauri` only connects the core with the interface.

### Failure and limit cases

Worlds and backups belong to the user, so a feature is not complete when only the normal case works. Cover the cases that apply:

- The port is in use, or there is not enough memory or disk space.
- Java or Docker is missing, stopped or too old.
- The server fails while it starts, or does not answer.
- The user presses the button twice.
- The app closes in the middle of the operation.
- A file is locked, damaged or missing.
- The path has spaces or accents.

Never test with your only copy of a world.

## Review and merge

GitHub compiles and tests every pull request on Windows and Linux. It also checks that the title follows Conventional Commits.

The maintainer tries each visible change in the app before the merge. The merge is a squash, so the title of the pull request becomes the commit on `main`.

If a user can notice the change, add a line to `CHANGELOG.md` under `[Unreleased]`.

## License

You keep the copyright of your contribution. When you send it, you agree to publish it under [GPL-3.0](LICENSE), the license of the project.
