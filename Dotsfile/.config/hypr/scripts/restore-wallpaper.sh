#!/usr/bin/env bash
# Restaura el último fondo y su tema cuando awww está listo.
exec "$(dirname -- "$0")/wallpaper-backend.sh" restore
