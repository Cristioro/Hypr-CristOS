#!/usr/bin/env bash
# Abrir o cerrar únicamente el lanzador CristOS.
set -u
if command -v quickshell >/dev/null 2>&1; then
  if quickshell ipc -c cristos-launcher call launcher close >/dev/null 2>&1; then
    exit 0
  fi
  exec quickshell -n -c cristos-launcher
elif command -v rofi >/dev/null 2>&1; then
  exec rofi -show drun
fi
exec fuzzel
