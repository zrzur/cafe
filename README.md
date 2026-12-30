# Zrzur Café

<p>
  <a href="https://github.com/zrzur/cafe/releases/latest"><img src="https://img.shields.io/github/v/release/zrzur/cafe?label=release" alt="Latest release"></a>
  <a href="./LICENSE"><img src="https://img.shields.io/github/license/zrzur/cafe" alt="License: AGPL-3.0"></a>
</p>

[Download](https://github.com/zrzur/cafe/releases/latest) · [What changed](./CHANGELOG.md) · [Website](https://zrzur.com) · [Official server](https://zrzur.cc/zrzur) · [All projects](https://github.com/zrzur)

**Voice and chat for a whole gaming café, on the café's own network.**

Zrzur Café is a small program for gaming cafés (internet cafés, LAN centres).
Players sign in on any PC with a name and a PIN, join a room, and talk and write
with the people around them. The voice goes from PC to PC inside the café, so
it costs no internet and stays clear even when the café's internet is slow or down.
It is part of [Zrzur](https://zrzur.com) and is open source.

<p align="center">
  <img src="docs/screenshots/player-call.png" width="260" alt="A voice room in the café: three players at their PCs and two friends from Zrzur">
  <img src="docs/screenshots/player-chat.png" width="260" alt="A room's chat, who is in voice, and who is in the café">
  <img src="docs/screenshots/owner-overview.png" width="260" alt="The owner panel: PCs, who is signed in, who is in voice">
</p>

| | |
|---|---|
| **0 MB** | of internet for voice and chat inside the café |
| **~12 MB** | of memory for the player app on a gaming PC (Windows 11, private memory, sign-in screen) |
| **64 / 96 / 128 kb/s** | voice quality, chosen by the owner (96 by default) |
| **7 languages** | العربية · English · Deutsch · Français · Español · Русский · 简体中文 |

## What it is

Two programs:

- **The server** (the "box") runs on one computer of the café: the counter PC,
  or a small Linux server with no screen. It keeps the accounts, the rooms and
  the chat, runs the voice server, and gives the owner a panel to run it all.
- **The player app** runs on every gaming PC. It finds the box by itself on the
  network. A player signs in, picks a room and talks.

Nothing is installed in the cloud, nothing needs an account on the internet,
and nothing leaves the café's network unless the owner turns on the Zrzur link.

## The problem

**Players in the same café talk through servers on the other side of the world.**

- **The voice takes a long way round.** Two friends three PCs apart join a
  voice chat app, and their voice goes out to a data centre and back. It uses
  the café's internet, which the games need, and it lags when the line is busy.
- **Café PCs forget everything.** Most cafés wipe their PCs on every restart.
  Every app asks for a sign-in again, and settings are gone.
- **Your neighbour is in your microphone.** Players sit side by side. The voice
  of the player next to you reaches your mic and goes to your team.
- **The owner sees nothing.** Who sits where, who is in voice, what is said in
  the rooms of their own café: none of it is in the owner's hands.

## Why we made it

**Because a café is already a network, and the people in it are already together.**

Zrzur was made for friends and communities, and a lot of them meet in gaming
cafés. So we made a voice and chat that lives in the café itself: as fast as
the café's network, free of internet costs, and run by the café's owner. When
friends outside the café want to join, the café's rooms can link with a Zrzur
server, and the voice and the chat cross over.

## The app

### Sign in on any PC, your settings follow you

<img src="docs/screenshots/player-signin.png" width="300" align="right" alt="Sign in with a name and a PIN, or make a new account">

A name and a PIN of 4 to 8 digits. No email, no phone number. Your settings
(microphone and speaker volume, push to talk, neighbour guard) are kept in your account on
the box, not on the PC, so they follow you to any PC in the café, even after the
PC was wiped.

The app writes nothing to the PC. It starts with Windows, finds the box by
itself, and only one copy runs at a time.

<br clear="right">

### Rooms

<img src="docs/screenshots/player-chat.png" width="300" align="right" alt="A room's chat, the rooms on the left, who is in voice and who is in the café on the right">

Rooms are made by the owner (*Lobby*, *Team 1*, *Team 2*…), and, if the owner
allows it, by the players: a player makes a voice room for their friends, locks
it or sets how many may join. A player's room closes by itself a minute after the
last person leaves, or at once when its maker closes it (one click, then a second
click to be sure).

Each room has its voice and its chat. A ring shows who is talking, and who has
the mic off. On the right: who is in the room's voice, and who else is in the
café, at which PC.

<br clear="right">

<p>
  <img src="docs/screenshots/player-call.png" width="300" alt="In a voice room: the café's players and two friends from Zrzur, marked with a globe">
  <img src="docs/screenshots/player-new-room.png" width="300" alt="A new room: its name, how many can join, locked or open">
  <img src="docs/screenshots/player-call-ar.png" width="300" alt="The same room in Arabic, right to left">
</p>

### Clear voice on the café's network

<img src="docs/screenshots/player-settings-voice.png" width="300" align="right" alt="Voice settings: microphone, speakers, mic check, neighbour guard, push to talk">

The café's network is fast and free, so voice here can be clearer than on the
internet: the owner picks Standard (64 kb/s), High (96 kb/s) or Studio
(128 kb/s). Push to talk works with any key, mouse button or gamepad button,
and leaves the key to your game.

### The neighbour guard

Your neighbour's voice reaches your microphone too. The **neighbour guard**
learns how loud *you* speak into your headset, and does not send sound that is
much quieter than you. Your neighbour is about 15 to 25 dB quieter in your mic
than you are. Settings: Off, Normal or Strong. In a very loud hall, push to talk
is the surest.

*Check mic* lets you hear yourself as the others hear you, after all the
cleaning, and *Play test sound* checks your headset.

<br clear="right">

### The owner panel

<img src="docs/screenshots/owner-overview.png" width="300" align="right" alt="The owner panel's overview">

The owner panel opens in the browser on the box (`http://127.0.0.1:47802`), and
from the owner's phone or the counter PC too, if the owner turns that on with a
password.

- **PCs**: every gaming PC with the app open, who sits at it and for how long,
  which room they are in. Mute a player, send a message to one PC, or sign
  someone out.
- **Rooms**: make, rename and delete rooms, read their chat and empty it.
- **Accounts**: the players' accounts; reset a PIN, ban or delete an account.
- **Announcements**: a message to every PC at once.
- **Activity**: who signed in where, who joined voice, what happened when.
- **Settings**: the café's name, the voice quality, rooms made by players.

<br clear="right">

<p>
  <img src="docs/screenshots/owner-hall.png" width="300" alt="The PCs page: who sits at which PC">
  <img src="docs/screenshots/owner-rooms.png" width="300" alt="The rooms page: who is in each room, linked rooms, the room's chat">
  <img src="docs/screenshots/owner-accounts.png" width="300" alt="Accounts: who is signed in where, new PIN, ban">
</p>
<p>
  <img src="docs/screenshots/owner-announce.png" width="300" alt="Announcements: to every PC or one, with ready-made messages">
  <img src="docs/screenshots/owner-activity.png" width="300" alt="Activity: sign-ins, voice and the owner's own actions">
  <img src="docs/screenshots/owner-settings.png" width="300" alt="Settings: the café's name, voice quality, rooms made by players">
</p>
<p>
  <img src="docs/screenshots/owner-overview-ar.png" width="300" alt="The owner panel in Arabic, right to left">
</p>

### With friends outside the café: the Zrzur link

<img src="docs/screenshots/owner-link.png" width="300" align="right" alt="The Zrzur link: a café room linked with a Zrzur channel, two friends speaking from Zrzur">

Optional, and the only part that uses the internet. The owner adds a bot to
their server on [zrzur.com](https://zrzur.com), pastes its token, and links each
café room with a Zrzur channel.

- **Chat**: café messages appear in the channel as "Sami · Café Name", and
  messages written on Zrzur appear in the café room as "Name · Zrzur". When the
  internet is down, messages wait on the box and go out later.
- **Voice too**: if the channel is a Zrzur voice channel, friends outside the
  café hear the café room and talk in it. In the café, **each friend from Zrzur
  is a person of their own**: their own name in the room and their own
  talking ring. The café's players go to Zrzur as one clear voice,
  mixed on the box with a soft limiter so that several people talking at once
  never clip.
- **What it costs**: the link uses the internet only while someone is in the
  room: up to about 100 MB an hour, plus about 25 MB for each person speaking
  from Zrzur. The panel shows how much the link used today.

<br clear="right">

## Install

| What | Where | File |
|---|---|---|
| Server, Windows 10/11 | the counter PC or any PC that stays on | `Zrzur-Cafe-Server-<version>-windows-setup.exe` |
| Server, Linux (x86_64, systemd) | a small server or mini-PC, no screen needed | `zrzur-cafe-server_<version>_amd64.deb` (Debian 12+, Ubuntu 22.04+) or `zrzur-cafe-server-<version>-linux-x86_64.tar.gz` (`sudo ./install.sh`) |
| App, Windows 10/11 | every gaming PC | `Zrzur-Cafe-<version>-windows-setup.exe` |

- **The server on Windows** runs as the service *Zrzur Café Server*. It starts
  with Windows, starts again by itself if it stops, and opens its ports to the
  café's own network only. The owner panel is in the Start menu. The café's
  data stays in `C:\ProgramData\ZrzurCafe` across updates and uninstalls (it is
  deleted only if you say so).
- **The server on Linux** runs as the systemd service `zrzur-cafe-server` under
  its own user, hardened. At the end of the install it prints the owner panel's
  address and its first password (kept in `/etc/zrzur-cafe-server/owner-password`).
  If `ufw` or `firewalld` is on, it opens the ports to private networks only.
- **The app on many PCs at once**, as administrator, nothing to click:
  `Zrzur-Cafe-<version>-windows-setup.exe /S /BOX=192.168.1.10`. `/BOX` is
  optional (the app finds the server by itself). It starts with Windows; add
  `/NOAUTOSTART` or `/NODESKTOP` to skip those. The server setup takes `/S`
  too, and `/VOICEIP=<address>` when the PC has several networks.
- **The owner panel from another device** (a phone, or a server with no
  screen): Settings → *Open from other devices* → set a password → On. Then
  open `http://<server address>:47802` on any device in the café. Five wrong
  passwords make that device wait five minutes.

## How it works

1. **The owner installs the server** on one computer. It starts the voice
   server ([LiveKit](https://livekit.io)) next to it, set up with no STUN and
   no outside address: the voice stays in the café.
2. **The app on each gaming PC finds the box** with a broadcast on the café's
   network (or the address given with `/BOX`).
3. **A player signs in, joins a room, and talks.** The voice goes from the
   player's PC to the box and on to the others in the room, over the café's
   network only.
4. **The owner watches and runs it all** from the owner panel.

### Network

The box needs inbound TCP 47801 (players), 47802 (owner panel, if opened to the
network), 7880, 7881 and UDP 47800, 50000–50200. The installers set this up,
for the café's own network only. The players only connect out, plus the box's
answer when they look for it.

### Tested

Every release is installed, used, updated and removed on clean systems before
it is published:

- **Windows**: both setups in Windows Sandbox (a fresh Windows 11), 51 checks:
  the service, its restart after a crash, the firewall rules, the folder
  permissions, the owner panel, sign-in, an update that keeps the café's data,
  and the uninstall.
- **Linux**: the `.deb` and the `.tar.gz` on Ubuntu 24.04 and Debian 12 with
  systemd: install, a real voice call through the box, a crash and restart, an
  update that keeps the café's data, remove and purge.
- **Voice**: five people in one room, three in the café and two from Zrzur,
  each heard on their own, with no echo back to where they came from.

## Questions

**Does it need the internet?**
No. Voice and chat inside the café work with no internet at all. Only the
optional Zrzur link uses it.

**Do players need a Zrzur account?**
No. They make a café account with a name and a PIN, on the box. It is kept only
in the café.

**Our PCs are wiped on every restart. Does that matter?**
No. The app keeps nothing on the PC: accounts and settings live on the box.
Install the app in the PCs' base image, and it is there after every restart.

**What about the player sitting next to me?**
The neighbour guard keeps their voice out of your mic (see above). In a very
loud hall, use push to talk.

**Where is the café's data?**
On the box only: `C:\ProgramData\ZrzurCafe` on Windows, `/var/lib/zrzur-cafe`
on Linux. Nothing is sent anywhere unless the Zrzur link is on.

**Is it free?**
Yes, and open source.

## Download

The installers are on the [releases page](https://github.com/zrzur/cafe/releases),
with a `SHA256SUMS.txt` to check them.

They are not signed yet. On Windows, choose *More info* → *Run anyway* the
first time. On a fresh Windows 11 with **Smart App Control** on, unsigned
setups are blocked; until the setups are signed, use a PC where Smart App
Control is off.

## What is where

| Folder or file | What it is |
| --- | --- |
| [`box/`](./box) | The café server and the owner panel |
| [`player/`](./player) | The app on each gaming PC |
| [`crates/`](./crates) | What both share, keys that work in other apps, and noise suppression |
| [`packaging/`](./packaging) | Installers for Windows and Linux, and their tests |
| [`docs/`](./docs) | The pictures in this README |
| [`Cargo.toml`](./Cargo.toml), [`Cargo.lock`](./Cargo.lock), [`.cargo/`](./.cargo) | Settings of the Rust build |
| [`CHANGELOG.md`](./CHANGELOG.md) | What changed in every version |
| [`LICENSE`](./LICENSE), [`NOTICE`](./NOTICE) | The licence, and where the code comes from |

## Build

```sh
cargo test --workspace
cargo build --release -p zrzur-cafe-box -p zrzur-cafe-player
```

The box needs `livekit-server` (LiveKit, Apache-2.0) next to it, or
`--livekit <path>`. Without it the box runs with chat only (`--no-voice`).

`cargo run -p zrzur-cafe-player --example voice_check` checks the voice end to
end against a running box (two bots, a tone, PASS or FAIL).

### Installers

- **Windows** (both setups, NSIS):
  `powershell -File packaging/windows/build.ps1 -LiveKit <folder with livekit-server.exe>`.
  Test them on a clean Windows: `packaging/windows/sandbox-test.wsb` runs
  `sandbox-test.ps1` in Windows Sandbox (installs, checks, updates,
  uninstalls, writes `report.txt`).
- **Linux** (`.deb` and `.tar.gz`, built in Ubuntu 22.04):
  `docker run --rm -v <repo>:/src:ro -v <cache>:/cache ubuntu:22.04 sh /src/packaging/linux/build.sh`.
  Test: `packaging/linux/test/run.sh` (systemd containers, `check.sh`).

The screenshots in this README are real, taken from Zrzur Café on Windows 11
with test accounts and test players. `ZRZUR_CAFE_DEMO=<name>:<pin>:<screen>`
signs the player in to a running box and opens one screen (`chat:<room>`,
`call:<room>`, `settings:<0|1|2>`, `new-room`), for screenshots and demos.

## All the screenshots

| The player app | |
|---|---|
| Sign in | [English](docs/screenshots/player-signin.png) · [العربية](docs/screenshots/player-signin-ar.png) |
| A room's chat | [English](docs/screenshots/player-chat.png) · [العربية](docs/screenshots/player-chat-ar.png) |
| In a voice room | [English](docs/screenshots/player-call.png) · [العربية](docs/screenshots/player-call-ar.png) |
| A new room | [English](docs/screenshots/player-new-room.png) |
| Settings | [Voice & audio](docs/screenshots/player-settings-voice.png) · [Language](docs/screenshots/player-settings-language.png) · [Account](docs/screenshots/player-settings-account.png) |

| The owner panel | |
|---|---|
| Overview | [English](docs/screenshots/owner-overview.png) · [العربية](docs/screenshots/owner-overview-ar.png) |
| PCs | [English](docs/screenshots/owner-hall.png) |
| Rooms | [English](docs/screenshots/owner-rooms.png) · [العربية](docs/screenshots/owner-rooms-ar.png) |
| Accounts | [English](docs/screenshots/owner-accounts.png) |
| Announcements | [English](docs/screenshots/owner-announce.png) |
| Activity | [English](docs/screenshots/owner-activity.png) |
| Zrzur link | [English](docs/screenshots/owner-link.png) · [العربية](docs/screenshots/owner-link-ar.png) |
| Settings | [English](docs/screenshots/owner-settings.png) |

## العربية باختصار

**زرزور كافيه**: صوت ودردشة لكل اللاعبين في مقهى الألعاب، على شبكة المقهى نفسها،
بلا إنترنت وبلا استهلاك بيانات.

- **التثبيت**: الخادم على جهاز واحد في المقهى (ملف تثبيت لـ Windows يعمل كخدمة تبدأ
  مع الجهاز، أو حزمة Linux للسيرفرات بلا شاشة)، والتطبيق على كل جهاز ألعاب (ويمكن
  تثبيته على كل الأجهزة دفعة واحدة: ‎`/S /BOX=<عنوان الخادم>`).
- **الصندوق** (الخادم): الحسابات والغرف والدردشة وخادم الصوت، ولوحة صاحب المقهى على
  `http://127.0.0.1:47802`، ومن هاتفه أو أي جهاز آخر بكلمة مرور إذا فتحها لذلك.
- **برنامج اللاعب** على كل جهاز ألعاب: يجد الصندوق وحده، تدخل باسمك ورمز من 4 إلى 8
  أرقام، وإعداداتك محفوظة في حسابك على الصندوق فتتبعك إلى أي جهاز.
- **حارس الجار**: اللاعبون جنب بعض، فصوت جارك يصل إلى مايكك. البرنامج يتعلّم مستوى
  صوتك أنت ولا يرسل الصوت الأخفض منه بكثير. وفي الصالة الصاخبة: الضغط للتحدث.
- **الربط مع زرزور** (اختياري، يحتاج إنترنت): بوت على سيرفرك في zrzur.com، وكل غرفة
  في المقهى مربوطة بقناة، والأصدقاء من خارج المقهى يُسمعون كلٌّ باسمه وصوته.

## License

AGPL-3.0-only, see [LICENSE](LICENSE) and [NOTICE](NOTICE). "Zrzur" and its
logo are trademarks of the Zrzur project.
