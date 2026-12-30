# Design

## Goal

Manage the Minecraft servers on one computer from one simple window. The app must work with servers that the user already has, and must not depend on how they were created.

## Parts

| Part | Contents |
| --- | --- |
| `crates/core` | Detection and management logic in Rust. It does not use Tauri. |
| `src-tauri` | The desktop app. It connects the core with the interface. |
| `src` | The interface, in Vue 3, TypeScript and Tailwind CSS. |

The core is separate so that another front end, such as a web page for a phone, can use it later.

## Detection

The app looks at the direct subfolders of the folder that the user chooses:

- A Compose file with a service that uses `itzg/minecraft-server` is a Docker server.
- A `server.properties` or `server.jar` file, with no Compose file, is a server without Docker.
- Any other folder is ignored.

A server with a file that cannot be read stays in the list, with the reason.

## Decisions for the next stages

These points are agreed but not built.

- **A server survives the app.** A small separate process starts each server without Docker, keeps its console and makes its backups. If the app closes or fails, the server continues. When the app opens again, it finds the process.
- **The app opens no network port.**
- **Nothing changes without a request.** The app writes its own `gestor.json` file in a server folder only when the user changes something there.
- **One backup method for all servers.** Backups are `.zip` files that the app reads again in full before it reports success. It does not use the system `tar` command: on Windows, `tar.exe` 3.8.9 crashed on files that some mods create.
- **A failed backup is visible.** Automatic backups that fail must show a notice, not only a line in a log.
- **A restore first saves the current world.**
- **A stop waits for the server to save.** The app does not end a server process by force without asking.

## Lessons from earlier scripts

- Test backups with a real modded server. A simulated world did not show the `tar` failure.
- Turn automatic saving on again when a backup fails.
- Skip `session.lock`. The running server locks it.
- The GraalVM variant of Java 21 made the Forge 1.20.1 installer fail in Docker with a checksum error.
- Before a start, check that the port is free and that there is enough memory.
