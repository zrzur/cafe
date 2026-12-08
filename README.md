# Zrzur Café

Voice and chat for everyone in one gaming café, on the café's own network.
No internet needed and no data used: the voice goes from PC to PC through a
small "box" program on one PC of the café.

Languages: العربية · English · Deutsch · Français · Español · Русский · 简体中文

## How it works

- **The box** (`zrzur-cafe-box.exe`) runs on one PC (the counter PC). It keeps
  the accounts, rooms and chat, starts the voice server next to it, and shows
  the **owner screen** at `http://127.0.0.1:47802` on that PC only.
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

The box PC needs inbound rules for TCP 47801, 7880, 7881 and UDP 47800,
50000–50200. The players only connect out. The voice server is set up with no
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

## العربية باختصار

**زرزور كافيه**: صوت ودردشة لكل اللاعبين في مقهى الألعاب، على شبكة المقهى نفسها،
بلا إنترنت وبلا استهلاك بيانات.

- **الصندوق** يعمل على جهاز واحد (جهاز الكاشير): الحسابات والغرف والدردشة وخادم
  الصوت، وشاشة صاحب المقهى على `http://127.0.0.1:47802` من هذا الجهاز فقط.
- **برنامج اللاعب** على كل جهاز ألعاب: يجد الصندوق وحده، تدخل باسمك ورمز من 4 إلى 8
  أرقام، وإعداداتك محفوظة في حسابك على الصندوق فتتبعك إلى أي جهاز.
- **حارس الجار**: اللاعبون جنب بعض، فصوت جارك يصل إلى مايكك. البرنامج يتعلّم مستوى
  صوتك أنت ولا يرسل الصوت الأخفض منه بكثير. وفي الصالة الصاخبة: الضغط للتحدث.
- **الربط مع زرزور** (اختياري، يحتاج إنترنت): بوت على سيرفرك في zrzur.com، وكل غرفة
  في المقهى مربوطة بقناة؛ الرسائل تنتظر في الصندوق إذا انقطع النت.

## License

AGPL-3.0-only, see `LICENSE` and `NOTICE`. "Zrzur" and its logo are
trademarks of the Zrzur project.
