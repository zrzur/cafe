Zrzur Café server for macOS (11 Big Sur or later)
=================================================

For a Mac that stays on in the café (a Mac mini at the counter, say).
Take the package for your Mac: "apple-silicon" (M1 and later) or "intel".

Install or update (keeps the café's data), in Terminal, in this folder:
    sudo ./install.sh

It runs in the background as the service "com.zrzur.cafe-server", under
its own hidden user, and starts with the Mac (no one needs to sign in).
At the end it prints the owner panel's address and its first password
(also kept in /usr/local/etc/zrzur-cafe-server/owner-password, root only).
On this Mac the panel is http://127.0.0.1:47802; from any PC or phone on
the café's network, use the address it prints.

Gaming PCs: install "Zrzur Café" (Windows or Mac). It finds this server by
itself; or install it with /BOX=<this Mac's address>.

    sudo launchctl print system/com.zrzur.cafe-server | head   is it running?
    tail -f /Library/Logs/ZrzurCafe/box.log                     its log
    /usr/local/etc/zrzur-cafe-server/options                    more options (--voice-ip)
    sudo ./uninstall.sh [--purge]                                remove (--purge: also the data)

The café's data: /Library/Application Support/ZrzurCafe

If the Mac's firewall is on, the install lets the server take connections.
Ports: UDP 47800 (finding the box), TCP 47801 (players), TCP 47802 (owner
panel), TCP 7880-7881 and UDP 50000-50200 (voice). Keep the Mac from
sleeping (System Settings > Energy): a sleeping Mac is a closed café.

The programs are not signed with an Apple Developer ID yet. The install
clears the "downloaded from the internet" mark on the copies it installs,
so macOS lets the service start.

---------------------------------------------------------------------

خادم Zrzur Café لنظام macOS

لجهاز Mac يبقى يعمل في المقهى (مثل Mac mini عند الصندوق). خذ الحزمة
المناسبة: apple-silicon لأجهزة M1 وما بعدها، أو intel.
التثبيت أو التحديث (تبقى بيانات المقهى)، في Terminal داخل هذا المجلد:
    sudo ./install.sh
يعمل في الخلفية كخدمة، بمستخدم خاص به، ويبدأ مع تشغيل الجهاز. في النهاية
يطبع عنوان لوحة صاحب المقهى وكلمة مرورها الأولى؛ افتحها من أي جهاز أو هاتف
على شبكة المقهى. أجهزة الألعاب تجد الخادم وحدها بعد تثبيت تطبيق Zrzur Café.
لا تدع الجهاز ينام: الجهاز النائم مقهى مغلق.
الإزالة:   sudo ./uninstall.sh   (مع ‎--purge تُحذف البيانات أيضاً)

Licences: Zrzur Café is AGPL-3.0-only (LICENSE, NOTICE). livekit-server
is LiveKit's own server, Apache-2.0 (LIVEKIT-LICENSE), built unchanged
from its source (github.com/livekit/livekit, the tag named in NOTICE).
