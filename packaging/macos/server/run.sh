#!/bin/sh
# Started by launchd as _zrzurcafe: the box with the options the owner chose
# in /usr/local/etc/zrzur-cafe-server/options (ZRZUR_CAFE_ARGS)
ZRZUR_CAFE_ARGS=""
[ -r /usr/local/etc/zrzur-cafe-server/options ] && . /usr/local/etc/zrzur-cafe-server/options
# shellcheck disable=SC2086
exec /usr/local/zrzur-cafe-server/zrzur-cafe-box \
    --data "/Library/Application Support/ZrzurCafe" \
    --log /Library/Logs/ZrzurCafe/box.log \
    --no-browser $ZRZUR_CAFE_ARGS
