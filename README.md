# MC Server Manager

A desktop app for Windows and Linux that manages the Minecraft servers on your computer, with or without Docker.

> **Early development.** The app finds and lists your servers. It cannot start or stop them yet.

## What works

- Choose a folder and see the servers in it: type, Minecraft version and port.
- Detect Docker servers that use the [`itzg/minecraft-server`](https://github.com/itzg/docker-minecraft-server) image, and servers without Docker.
- Use the app in English or Spanish.

The app only reads your server folders. It does not change them.

## Plan

1. Start, stop and restart servers. Show their state and console.
2. Make, check and restore backups.
3. Manage players and settings.
4. Tray icon, crash notices and sleep prevention.

Mods and modpacks are out of scope. [Modrinth](https://modrinth.com) and CurseForge already do that well.

Read [the design](docs/design.md) for the reasons behind the plan.

## Contribute

Read [the contributing guide](CONTRIBUTING.md) to set up the project, report a problem or propose a change.

## License

[GPL-3.0](LICENSE). You can use, change and share the app. If you distribute a changed version, you must share its source code under the same license.

---

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
