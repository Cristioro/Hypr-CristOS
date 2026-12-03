#!/usr/bin/env bash

case "${1:-}" in
    count)
        if command -v emerge >/dev/null 2>&1; then
            pending=$(LC_ALL=C emerge --pretend --update --deep --newuse --quiet \
                --oneshot --color=n @world 2>/dev/null) || exit 1
            awk '/^\[(ebuild|binary)[[:space:]]/ && $0 ~ /^\[[^]]+[[:space:]][UR][[:space:]]/ { n++ } END { print n + 0 }' <<<"$pending"
        else
            checkupdates 2>/dev/null | awk 'END { print NR }'
        fi
        ;;
    open)
        if command -v emerge >/dev/null 2>&1; then
            exec foot -a cristos-update -e bash -c '
                sudo emerge --sync &&
                    sudo emerge --ask --update --deep --newuse --getbinpkg @world
                printf "\nPulsa Enter para cerrar…"
                read -r
            '
        fi
        exec foot -a cristos-update -e paru -Syu
        ;;
    *)
        printf 'Uso: %s count|open\n' "${0##*/}" >&2
        exit 2
        ;;
esac
