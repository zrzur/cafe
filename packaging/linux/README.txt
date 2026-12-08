Zrzur Café server for Linux (x86_64, systemd)
=============================================

Install or update (keeps the café's data):
    sudo ./install.sh

It runs as the service "zrzur-cafe-server" and starts with the server.
At the end it prints the owner panel's address and its first password
(also kept in /etc/zrzur-cafe-server/owner-password, root only).
Open the panel from any PC or phone on the café's network.

Gaming PCs: install "Zrzur Café" (Windows). It finds this server by
itself; or install it with /BOX=<this server's address>.

    systemctl status zrzur-cafe-server      is it running?
    journalctl -u zrzur-cafe-server -f      its log
    /etc/default/zrzur-cafe-server          more options (--voice-ip)
    sudo ./uninstall.sh [--purge]           remove (--purge: also the data)

Ports, opened to private networks only if ufw or firewalld is on:
UDP 47800 (finding the box), TCP 47801 (players), TCP 47802 (owner
panel), TCP 7880-7881 and UDP 50000-50200 (voice).

---------------------------------------------------------------------

خادم Zrzur Café لنظام Linux

التثبيت أو التحديث (تبقى بيانات المقهى):   sudo ./install.sh
يعمل كخدمة باسم zrzur-cafe-server ويبدأ مع تشغيل الخادم. في النهاية
يطبع عنوان لوحة صاحب المقهى وكلمة مرورها الأولى؛ افتحها من أي جهاز أو
هاتف على شبكة المقهى. أجهزة الألعاب تجد الخادم وحدها بعد تثبيت تطبيق
Zrzur Café عليها.
الإزالة:   sudo ./uninstall.sh   (مع ‎--purge تُحذف البيانات أيضاً)

Licences: Zrzur Café is AGPL-3.0-only (LICENSE, NOTICE). livekit-server
is LiveKit's own server, Apache-2.0 (LIVEKIT-LICENSE).
