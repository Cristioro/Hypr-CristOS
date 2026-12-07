#!/usr/bin/env bash
# Alterna la ventana de Ajustes de CristOS.
set -u

exec "${CRISTOS_CC_BIN:-$HOME/.local/bin/cristos-cc-rust}" --settings
