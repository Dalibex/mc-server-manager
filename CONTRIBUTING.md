# Contributing

Thank you for helping. Write issues, pull requests and code in English, and follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Report a problem or an idea

[Open an issue](https://github.com/Dalibex/mc-server-manager/issues/new/choose). Report a vulnerability in private, as [SECURITY.md](SECURITY.md) explains.

Mods and modpacks are out of scope, at least in the short term. [The design](docs/design.md) explains what the app does and why.

## Set up the project

You need [Rust](https://rustup.rs), Node.js 24, [pnpm](https://pnpm.io) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```sh
pnpm install
pnpm tauri dev
```

## Make a change

1. For a new feature, agree on it in its issue before you write code. A small fix does not need an issue.
2. Create a branch from `main`, such as `feat/12-start-server`.
3. Make the change and run the checks:

   ```sh
   pnpm test
   pnpm build
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   ```

4. Open a pull request to `main`. Its title follows [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), such as `feat: stop a server`, because it becomes the commit on `main`.

GitHub runs the same checks on Windows and Linux. The maintainer tries each visible change in the app before the merge.

## Add a language

1. Copy `src/locales/en.json` with the code of the language as its name, such as `fr.json`, and translate its texts. Keep the values between braces, such as `{name}`.
2. Add its line to `src/languages.ts`.
3. For the Windows installer, copy `src-tauri/installer/English.nsh` with [the name that NSIS uses](https://github.com/tauri-apps/tauri/tree/dev/crates/tauri-bundler/src/bundle/windows/nsis/languages), such as `French.nsh`, and translate it. Add it to `languages` and `customLanguageFiles` in `src-tauri/tauri.conf.json`.

`pnpm test` says which texts are missing.

## What to keep in mind

- The logic goes in `crates/core`, with tests. `src-tauri` only connects it with the interface.
- Every text of the interface is in every file of `src/locales`.
- If a user can notice the change, add a line to `CHANGELOG.md`.
- Never test with your only copy of a world.

Worlds and backups belong to the user, so test what happens when something fails. Cover the cases that apply:

- The port is in use, or there is not enough memory or disk space.
- Java or Docker is missing or stopped.
- The server does not start or does not answer.
- The user presses the button twice, or closes the app in the middle.
- A file is locked, damaged or missing, or its path has spaces or accents.

## Publish a release

Only the maintainer does this.

1. In a pull request, write the new version in `package.json`, `src-tauri/tauri.conf.json` and both `Cargo.toml` files that have one. Move the notes of `CHANGELOG.md` from `[Unreleased]` to that version.
2. After the merge, push the tag:

   ```sh
   git tag v0.2.0
   git push origin v0.2.0
   ```

3. GitHub builds a `.exe` for Windows and a `.deb` for Ubuntu and Debian. It signs them with the key in the secrets of the repository, and puts them in a draft release, with the notes of that version from `CHANGELOG.md` and the file `latest.json`. Try the installers and publish the draft. From that moment, the installed apps update to it.

## License

You keep the copyright of your contribution, and you agree to publish it under [GPL-3.0](LICENSE).
