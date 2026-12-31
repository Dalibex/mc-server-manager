# MC Server Manager

A desktop app for Windows and Linux that manages the Minecraft servers on your computer, with or without Docker.

> **First version.** Download the installer for Windows, Ubuntu or Debian from [the releases](https://github.com/Dalibex/mc-server-manager/releases). Keep your own copy of your worlds. The installers are not signed, so Windows can warn you before it opens the file.

## What it does

- Finds the servers in a folder: Vanilla, Paper, Fabric, Forge and NeoForge, or Docker with the [`itzg/minecraft-server`](https://github.com/itzg/docker-minecraft-server) image.
- Starts, stops and restarts them, and shows their state, CPU, memory and live console.
- Shows the players of each server with their skins, and kicks them, bans them or makes them operators.
- Creates backups by hand or on its own, checks each one in full, and restores them.
- Chooses the memory and the right Java for each server, and downloads Java if it is missing.
- Changes the options of the game and the whitelist, and previews the message of the server.
- Speaks English and Spanish, with a dark theme and a light one.

## Plan

- Notices when a server closes by itself, and no sleep of the computer while a server is open.
- A version for the terminal, for Linux computers without a window.

Mods and modpacks are out of scope. [Modrinth](https://modrinth.com) and CurseForge already do that well.

Read [the design](docs/design.md) for the reasons behind the plan.

## Contribute

Read [the contributing guide](CONTRIBUTING.md) to set up the project, report a problem or propose a change.

## License

[GPL-3.0](LICENSE). You can use, change and share the app. If you distribute a changed version, you must share its source code under the same license.

---

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.

The logos of Fabric, Forge and Paper belong to their projects. [Their sources and licenses](src/assets/loaders/README.md) are next to the files.
