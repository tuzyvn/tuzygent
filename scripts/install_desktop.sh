#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_SRC="${ROOT_DIR}/target/release/tuzygent-desktop"
BIN_DST="${HOME}/.local/bin/tuzygent-desktop"
ICON_DST="${HOME}/.local/share/icons/hicolor/scalable/apps/tuzygent-desktop.svg"
DESKTOP_DST="${HOME}/.local/share/applications/tuzygent-desktop.desktop"

if [[ ! -x "${BIN_SRC}" ]]; then
    cargo build --release -p agent-desktop --manifest-path "${ROOT_DIR}/Cargo.toml"
fi

mkdir -p "$(dirname "${BIN_DST}")" "$(dirname "${ICON_DST}")" "$(dirname "${DESKTOP_DST}")"
install -Dm755 "${BIN_SRC}" "${BIN_DST}"
install -Dm644 "${ROOT_DIR}/crates/agent-desktop/assets/tuzygent-desktop.svg" "${ICON_DST}"
sed -e "s|^Exec=.*|Exec=${BIN_DST}|" -e "s|^Path=.*|Path=${ROOT_DIR}|" "${ROOT_DIR}/crates/agent-desktop/assets/tuzygent-desktop.desktop" > "${DESKTOP_DST}"
chmod 644 "${DESKTOP_DST}"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${HOME}/.local/share/applications" || true
fi

echo "Installed Tuzygent Desktop:"
echo "  Binary : ${BIN_DST}"
echo "  Icon   : ${ICON_DST}"
echo "  Entry  : ${DESKTOP_DST}"
