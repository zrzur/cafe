# Zrzur Café

Voice and chat for everyone in one gaming café, on the café's own network.
No internet needed and no data used: the voice goes from PC to PC through a
small "box" program on one PC of the café.

Languages: العربية · English · Deutsch · Français · Español · Русский · 简体中文

## Install

Two programs: the **server** on one computer of the café, the **app** on every
gaming PC.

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
  `/NOAUTOSTART` or `/NODESKTOP` to skip those. The server takes `/S` too,
  and `/VOICEIP=<address>` when it has several networks.
- **The owner panel from another device** (a phone, or a server with no
  screen): Settings → *Open from other devices* → set a password → On. Then
  open `http://<server address>:47802` on any device in the café. Five wrong
  passwords make that device wait five minutes.

## How it works

- **The box** (`zrzur-cafe-box.exe`) runs on one PC (the counter PC). It keeps
  the accounts, rooms and chat, starts the voice server next to it, and shows
  the **owner screen** at `http://127.0.0.1:47802` on that PC (and on the
  owner's other devices, with a password, if he turns that on).
- **The player app** (`zrzur-cafe.exe`) runs on every gaming PC. It finds the
  box by itself, you sign in with a name and a PIN (4–8 digits), pick a room,
  talk and write. It writes nothing to the PC: your settings live in your
  account on the box, so they follow you to any PC (café PCs are often wiped
  on restart).

### Players sitting side by side

Your neighbour's voice reaches your microphone too. The **neighbour guard**
learns how loud *you* speak into your headset and does not send sound that is
much quieter than you (your neighbour is about 15–25 dB quieter in your mic).
Settings → Off / Normal / Strong. In a loud hall, **push to talk** (any key,
mouse button or gamepad button) is the surest.

### Link with a Zrzur server (optional, uses the internet)

On the owner screen, *Link with Zrzur*: add a bot to your server on zrzur.com
(allow *Send messages* and *Masquerade*), paste its token, then give each café
room the ID of a channel. Café messages appear in the channel as
"Sami · Café Name"; messages written in the channel appear in the café room as
"Name · Zrzur". When the internet is down, messages wait on the box and go out
later. The owner screen shows how much internet the link used today.

## Network

The box needs inbound TCP 47801 (players), 47802 (owner panel, if opened to the
network), 7880, 7881 and UDP 47800, 50000–50200 (the installers set this up).
The players only connect out, plus the box's answer when they look for it. The voice server is set up with no
STUN and no external address: nothing leaves the café's network unless the
Zrzur link is on.

## Build (Windows)

```
set CARGO_TARGET_DIR=E:\zrzur-work\cafe-target
cargo build --release -p zrzur-cafe-box -p zrzur-cafe-player
cargo test --workspace
```

The box needs `livekit-server.exe` (LiveKit, Apache-2.0) next to it, or
`--livekit <path>`. Without it the box runs with chat only (`--no-voice`).

`cargo run -p zrzur-cafe-player --example voice_check` checks the voice end to
end against a running box (two bots, a tone, PASS or FAIL).

### Installers

- Windows (both setups, NSIS):
  `powershell -File packaging/windows/build.ps1 -LiveKit <folder with livekit-server.exe>`.
  Test them on a clean Windows: `packaging/windows/sandbox-test.wsb` runs
  `sandbox-test.ps1` in Windows Sandbox (installs, checks 50+ things, updates,
  uninstalls, writes `report.txt`).
- Linux (`.deb` and `.tar.gz`, built in Ubuntu 22.04):
  `docker run --rm -v <repo>:/src:ro -v <cache>:/cache ubuntu:22.04 sh /src/packaging/linux/build.sh`.
  Test: `packaging/linux/test/` (systemd containers, `check.sh`).

## العربية باختصار

**زرزور كافيه**: صوت ودردشة لكل اللاعبين في مقهى الألعاب، على شبكة المقهى نفسها،
بلا إنترنت وبلا استهلاك بيانات.

- **التثبيت**: الخادم على جهاز واحد في المقهى (ملف تثبيت لـ Windows يعمل كخدمة تبدأ
  مع الجهاز، أو حزمة Linux للسيرفرات بلا شاشة)، والتطبيق على كل جهاز ألعاب (ويمكن
  تثبيته على كل الأجهزة دفعة واحدة: ‎`/S /BOX=<عنوان الخادم>`).
- **الصندوق** (الخادم): الحسابات والغرف والدردشة وخادم الصوت، وشاشة صاحب المقهى على
  `http://127.0.0.1:47802`، ومن هاتفك أو أي جهاز آخر بكلمة مرور إذا فتحتَها لذلك.
- **برنامج اللاعب** على كل جهاز ألعاب: يجد الصندوق وحده، تدخل باسمك ورمز من 4 إلى 8
  أرقام، وإعداداتك محفوظة في حسابك على الصندوق فتتبعك إلى أي جهاز.
- **حارس الجار**: اللاعبون جنب بعض، فصوت جارك يصل إلى مايكك. البرنامج يتعلّم مستوى
  صوتك أنت ولا يرسل الصوت الأخفض منه بكثير. وفي الصالة الصاخبة: الضغط للتحدث.
- **الربط مع زرزور** (اختياري، يحتاج إنترنت): بوت على سيرفرك في zrzur.com، وكل غرفة
  في المقهى مربوطة بقناة؛ الرسائل تنتظر في الصندوق إذا انقطع النت.

## License

AGPL-3.0-only, see `LICENSE` and `NOTICE`. "Zrzur" and its logo are
trademarks of the Zrzur project.
