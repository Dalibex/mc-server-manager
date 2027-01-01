<p align="center"><img src="src-tauri/icons/128x128.png" width="96" alt=""></p>

<h1 align="center">MC Server Manager</h1>

<p align="center">A desktop app to start, back up and monitor the Minecraft servers on your computer.</p>

<p align="center">
  <a href="https://github.com/Dalibex/mc-server-manager/releases/latest"><img src="https://img.shields.io/github/v/release/Dalibex/mc-server-manager?label=version" alt="Latest version"></a>
  <a href="https://github.com/Dalibex/mc-server-manager/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Dalibex/mc-server-manager/ci.yml?branch=main&label=checks" alt="State of the checks"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-blue" alt="Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Dalibex/mc-server-manager" alt="License"></a>
</p>

MC Server Manager works with the servers that you already have. Choose the folder that contains them, and the app finds each one and leaves it where it is, with or without Docker. If you have none, the app creates your first one.

![A stopped server starts, two players join, and the app makes a backup and checks it.](docs/images/demo.gif)

## Features

**Run**

- New vanilla servers in one page, in any version from 1.2.5: name, version, memory and port. The app downloads the game from Mojang and checks it.
- Start, stop and restart each server with a button. The app saves the world first.
- Console with search, filters, and the answer to each command.
- One sentence that says whether a server is doing well, or what needs attention.
- Who is playing, and for how long.
- CPU and memory of each server in the last 10 minutes, hour or day.
- When people play on each server, and the hours of each player.
- The right Java for each version of Minecraft, with a download if it is missing.
- Menu in the hidden icons, so the servers continue without the window.
- Restarts, messages in the chat and commands at the hour that you choose, while the app is open.
- A server that closes by itself can start again on its own.

**Protect**

- Backups by hand or automatic, also while people play.
- Each backup is read again in full before the app reports success.
- A restore saves the current world first.
- When Windows shuts down, the app asks for time until the worlds are saved.

**Configure**

- Players with their skins, and buttons to kick, ban or make operators.
- Whitelist, operators and banned players. The whitelist also changes while the server is stopped, except with Docker.
- A tab to invite friends, with the address for each one and a check from outside your home.
- Options of the game with an explanation, and an editor for the message of the server.
- Memory and Java options, with a guide.
- The usual options of a server with Docker, in its Compose file, without losing your comments.

The app is in English and Spanish, with a dark theme and a light one, and ten main colors, one for each material of the game.

## Supported servers

| Type | How it runs |
| --- | --- |
| Vanilla, Paper, Fabric, Forge, NeoForge | With the Java on your computer |
| The same types in Docker | With the [itzg/minecraft-server](https://github.com/itzg/docker-minecraft-server) image and a Compose file |

## Screenshots

![All the servers on the home page, with the people who play on each one.](docs/images/home.png)

<details>
<summary>Summary</summary>

![One sentence says that a server is doing well. Below it are the players and the use of the computer.](docs/images/summary.png)

</details>
<details>
<summary>Console</summary>

![The log of a server, and below it the commands with their answers.](docs/images/console.png)

</details>
<details>
<summary>Players</summary>

![The connected players, with a button for each action.](docs/images/players.png)

</details>
<details>
<summary>Backups</summary>

![A backup in progress, and how often the app makes them.](docs/images/backups.png)

</details>

## Installation

Download the installer from the [latest release](https://github.com/Dalibex/mc-server-manager/releases/latest):

| System | File |
| --- | --- |
| Windows | `x64-setup.exe` |
| Ubuntu and Debian | `amd64.deb` |

> [!NOTE]
> This is an early version, so keep your own copy of your worlds. The installers are not signed, and Windows can show a warning before it opens the file.

The app has no account, no ads and no telemetry. [SECURITY.md](SECURITY.md) lists what it reads and when it connects to the internet.

## Roadmap

Mods and modpacks are out of scope, at least in the short term. [Modrinth](https://modrinth.com) and [CurseForge](https://www.curseforge.com/minecraft) already cover them.

## Contributing

[Open an issue](https://github.com/Dalibex/mc-server-manager/issues/new/choose) to report a problem or propose a feature. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build the app, and [the design](docs/design.md) explains the decisions behind it. The core is in Rust, and the interface uses Tauri and Vue.

## License

[GPL-3.0](LICENSE).

MC Server Manager is not an official Minecraft product. It is not approved by or associated with Mojang or Microsoft. The logos of Fabric, Forge and Paper belong to their projects, with [their sources and licenses](src/assets/loaders/README.md). The servers and the players in the screenshots are invented.
