# Changelog

This file lists the changes that a user of the app can notice. It follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.3.0] - 2027-01-02

### Added

- Home page with all your servers: who is playing, since when each one runs if it does not use Docker, when the others closed and their last backup. You can start, stop and restart them from there.
- Banner for each server, on that page and on its own one. Choose a landscape of your Minecraft, if the game is installed on the computer, a plain color, nothing at all, or your own image.
- The app keeps itself up to date. It looks for a new version when it opens and once a day. It installs it when it opens if no server of the app is running, or when you press the button. You can turn this off in the settings.
- The version of the app, in the settings, with a link to the GitHub page of its author.
- Groups in the side panel, which open and close. Drag the servers and the groups to put them in your order, or move them with Alt and the arrow keys. The home page follows the same order. No folder moves on the disk.
- The whitelist of a server without Docker can change while the server is stopped: add and remove players, and turn it on or off.
- Button that makes a running server read its whitelist again.
- When a server closes by itself, its page says why if the app knows it, such as a mod that fails or not enough memory, and what you can do. It also says when the world was last saved, and copies a report to ask for help. The app takes out of it the IP addresses, passwords and user names that it recognizes.
- Create a vanilla server from the app, in any version that Mojang has for servers: the releases from 1.2.5, and the snapshots after 1.18.1. You choose its name, version, memory and port, and accept the EULA. The app downloads the game from Mojang and checks it.
- If you have no folder for your servers yet, the app can create one.
- The app starts the servers from 1.7 to 1.18 with the protection of Mojang against the Log4Shell security hole, also the ones that you already had. With mods or plugins, the app tells you when only the loader can close it.
- The state, the console, the player lists and the backups of the vanilla servers from before 1.7 work. Before 1.5, the server must be stopped for a backup, because the game does not say when it has written the whole world. The automatic ones begin when it stops.
- The usual options of a server with Docker, such as its memory, players and difficulty, in its settings. The app changes only those values in the Compose file, keeps your comments and saves a copy of the file first. It says which ones it cannot change, and why.
- When people play on a server: a table with the days and the hours, in the tab of the players. The app measures it while it is open, and the data stays on your computer.
- The hours of each player on a server, with the time from before you used the app.
- The summary of a server says at once whether it is doing well, or what needs attention: it runs slowly, it no longer saves its world, or its last backup failed, is old or does not exist. It also says when the last checked backup was, with a button that creates one.
- The players who are inside are in the summary with their faces, and with how long each one has been playing.
- Tasks for each server: a restart, a message in the chat or a command, at the hour and on the days that you choose. A restart can warn the players and wait until nobody plays. The app has to be open, or in the hidden icons.
- Option to start a server again when it closes by itself, without Docker. Its summary then says when it closed and why, until you have read it.
- Tab to invite friends to a server, with the address for each way to play: in your home, with Hamachi, or through the router. It checks from the internet whether the server answers, only when you ask for it, and warns you if anybody can join.
- Options to turn off the animations, the blur with the shadows and, on Windows, the hardware acceleration, for a slow computer.
- Delete a server from the app. It goes to the trash of the system, with its world and its backups, after you write its name. With Docker, its container goes too, and its volumes stay.

### Changed

- The app opens on the home page, and no longer on the first server.
- Shorter texts. The app explains errors, dangers and what leaves your computer, and little more. The question before a restore no longer says how much space the saved world takes.
- The options of `server.properties` are together in one card, with the search on top.
- The app has its own title bar, with its icon and its name, and the page has a round corner.
- The installer for Windows has the look of the app, and is also in Spanish. With the same version already installed, it offers to reinstall or repair it.
- The main color of the app is amethyst. You can choose another one of ten materials in the settings of the app: emerald, diamond, lapis lazuli, redstone, gold, copper, iron, netherite or cherry. The icon has the colors of all of them. Green only means that something goes well. If you have Minecraft installed, the title bar shows the stone of your color.
- The question before a stop or a restart says so when the app does not know whether somebody is inside.

### Fixed

- Backups of a running server without Docker work with Minecraft 26.3 and newer. The app did not understand the answers of the game, and after some minutes it said that the backup had failed.
- The console finds the answers to your commands in Minecraft 26.3 and newer.
- A server that failed while it was running could look like one that you had stopped, also if you pressed the button to stop it after the failure.
- In a folder with both `docker-compose.yml` and `docker-compose.yaml`, the app reads the one that Docker uses.
- After a restore of an older backup, the total running time stayed at the one of before until you closed the app.
- A change in the settings of a server whose folder had another name created an empty folder with the old name.
- After a change to an empty folder, the app went on with the automatic backups of the servers of the folder before.

## [0.2.0] - 2026-12-31

### Added

- Button in the summary of a server that opens its folder.
- The log of the console shows in green what your commands leave there, and a filter shows only those lines.
- Any frequency and number of automatic backups, with the space that they will take.
- The side panel can collapse to its icons, and its border moves to change the width.
- When each server closed, and how long its world has run in total.
- The menu of the hidden icon shows your servers with the color of their state, and starts, saves, backs up and stops them.
- Windows waits until the servers have saved when you shut down the computer or sign out.
- Choice of the part of an image that becomes the icon of a server.
- Most items and blocks of Minecraft as the icon of a server, if the game is installed on the computer.
- Backups of a server with Docker while Docker is closed. The app discards the backup if Docker opens in the middle.

### Changed

- A command with no answer says what happened, such as "Sent to the chat" after `say`.
- The app asks before a backup, and says how much space it will take.
- Before a restore, the app says clearly that it saves the current world first, and how much space that takes.
- The app goes on in the hidden icons when its window closes, unless you turn it off. The first time, it says where it is.
- With that option off, a second attempt to close the window saves and stops the servers before the app closes.
- In Spanish, the hardcore mode has the name that players use.
- Round buttons with an icon start, stop and restart a server. The app always asks before a stop or a restart.

### Fixed

- A backup could look good although the game wrote the world during the copy: after `save-all` or `save-on` in the console, or if another program opened the server. The app now discards it.
- A restore of a world without `level.dat`, such as after a power cut, deleted it without a backup.
- A restore does not begin to replace the world if another program has opened the server in the meantime.
- The app asked for permission in the firewall of Windows, although it receives no connections. Java still asks for it, because your server does.
- With a wrong clock, an automatic backup could disappear right after the app made it.
- After the window had closed several times, one press in the menu of the icon ran several times.
- The app could close before you could read that a backup had failed.
- The arrow of the lists was too near the border.
- A server folder from another person could close the app, fill the memory, change a file outside that folder or connect to another computer, only because the app listed it or saved something in it.
- A damaged file with the settings of the app stopped every new choice of a folder. The app now keeps that file as `settings.json.old` and goes on with its usual settings.
- The app reads `server.properties` as the game does: old files with accents, an option that appears twice, and options written with `:` or a space.
- The app asked for the EULA again if its file said `eula=TRUE`.
- The icons of the app for Vanilla, Forge, NeoForge, Paper and the gray one were small and in a corner when you gave them to a server. Choose the icon again to correct it.

## [0.1.0] - 2026-12-30

### Added

- List of the Minecraft servers in a folder, with their type, version and port.
- Detection of servers with Docker and without Docker.
- Status of each server, updated every 2 seconds: running, starting, stopped or unknown, with the reason.
- Start and stop of servers, with Docker and without Docker. The app saves the world before a server closes, and shows the last lines of a server that closes by itself.
- Backups of the world, by hand and automatic, that the app checks in full. A restore saves the current world first.
- Download of the Java that a server needs, from the Adoptium project.
- All the options of `server.properties`, except the passwords, with a search and an explanation of the usual ones. A button opens the file in the text editor.
- Editor for the message of the server, with colors, symbols and a preview.
- Players of each server, connected or not, with their skins and a search. You can kick them, ban them or make them operators.
- Whitelist, operators and banned players.
- Restart of a server, its running time, and charts of its CPU and memory in the last 10 minutes, hour or day, with the average and the highest value.
- Live console of each server. Your commands and their answers have their own panel, and the log has a search and a filter for warnings and errors.
- Choice of the memory, the Java version and more options for Java, for each server. A guide explains some of those options and adds them for you.
- Icon for each type of server, or one of your own that the game shows too.
- Servers can stay open after the window closes. The app waits next to the clock.
- The app can always stay next to the clock when the window closes, to go on measuring the servers and making the backups.
- Dark theme, light theme, or the one of the system.
- Interface in English and Spanish, which you can choose.

[Unreleased]: https://github.com/Dalibex/mc-server-manager/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/Dalibex/mc-server-manager/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Dalibex/mc-server-manager/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Dalibex/mc-server-manager/releases/tag/v0.1.0
