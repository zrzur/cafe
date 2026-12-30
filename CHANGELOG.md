# Changelog

Every version of Zrzur Café, newest first. The files of each version are on its [release page](https://github.com/zrzur/cafe/releases).

## [Unreleased]

### Changed

- The README says what each folder is.

## [0.1.0] - 2026-12-08

The first release of Zrzur Café: voice and chat for a whole gaming café, on the café's own network, with no internet needed.

**Two programs**
- **The server** (the "box") on one computer of the café: accounts, rooms, chat and the voice server, plus the owner panel.
- **The player app** on every gaming PC: it finds the box by itself, and a player signs in with a name and a PIN of 4 to 8 digits.

**For players**
- Settings live in your account on the box and follow you to any PC, even after the PC was wiped.
- Rooms made by the owner, and rooms made by players: lock one or set how many may join. It closes by itself a minute after the last person leaves, or when its maker closes it.
- Clear voice at the quality the owner picks: 64, 96 or 128 kb/s.
- The **neighbour guard** keeps the voice of the player next to you out of your mic. Push to talk works with any key, mouse button or gamepad button.
- 7 languages: العربية, English, Deutsch, Français, Español, Русский, 简体中文.

**For the café's owner**
- An owner panel in the browser: PCs and who sits at them, rooms and their chat, accounts, announcements to every PC, activity, settings.
- Open it from your phone or the counter PC too, with a password.

**With friends outside the café (optional)**
- Link café rooms with channels on a Zrzur server. Messages cross both ways and wait on the box while the internet is down.
- With **Voice too**, friends on Zrzur hear the café room and talk in it, each as a person of their own in the café.

**Installers**
- Windows server setup: a service that starts with Windows and restarts by itself, with firewall rules for the café's network only. The café's data is kept across updates.
- Linux server: `.deb` for Debian 12+ and Ubuntu 22.04+, or a `.tar.gz` with `install.sh`, running as a hardened systemd service.
- Windows player setup: install on every PC at once with `/S /BOX=<server address>`.
- Tested on clean systems before release: Windows Sandbox (51 checks), Ubuntu 24.04 and Debian 12 (install, a real voice call, crash and restart, update, remove).

**macOS (player app, added 2026-12-09)**
- The player app for Mac: `Zrzur-Cafe-0.1.0-mac-apple-silicon.dmg` (M1 and newer) and `Zrzur-Cafe-0.1.0-mac-intel.dmg`, macOS 11 or newer. The café's server runs on Windows or Linux.
- Open the disk image and drag **Zrzur Café** to Applications. The app is not signed with an Apple Developer ID yet: the first time, macOS refuses to open it. Go to System Settings → Privacy & Security and choose **Open Anyway**. Allow the microphone and the local network when the app asks.
- Built and tested on GitHub's Macs: the tests, the app's signature, and the app opened against a box (sign-in, rooms, chat, settings). Built from the `feat/macos` branch, commit 5093cd0 (the same player as 0.1.0, plus the macOS packaging and the software renderer on macOS). Check the files with `SHA256SUMS-macos.txt`.

[0.1.0]: https://github.com/zrzur/cafe/releases/tag/v0.1.0
