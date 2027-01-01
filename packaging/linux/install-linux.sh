#!/usr/bin/env bash
# Instalador de ReaderFast (Rust) para Linux x86_64. No requiere sudo.
set -euo pipefail

REPO="LUISFTEC/readerfast"
BIN_DIR="${HOME}/.local/bin"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/readerfast"
APPS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICONS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

mkdir -p "$BIN_DIR" "$DATA_DIR" "$APPS_DIR" "$ICONS_DIR"

# 1. Instalar binario + Piper (desde paquete local si existe, o descargando la última release de GitHub)
if [[ -f "$SCRIPT_DIR/readerfast" ]]; then
  echo "Instalando ReaderFast desde el paquete local…"
  install -m 755 "$SCRIPT_DIR/readerfast" "$BIN_DIR/readerfast"
  if [[ -d "$SCRIPT_DIR/piper" ]]; then
    rm -rf "$DATA_DIR/piper"
    cp -a "$SCRIPT_DIR/piper" "$DATA_DIR/piper"
    chmod +x "$DATA_DIR/piper/piper"
  fi
  if [[ -f "$SCRIPT_DIR/icon.png" ]]; then
    install -m 644 "$SCRIPT_DIR/icon.png" "$ICONS_DIR/readerfast.png"
  fi
else
  echo "Descargando última versión de ReaderFast para Linux desde GitHub…"
  TMPDIR="$(mktemp -d)"
  trap 'rm -rf "$TMPDIR"' EXIT
  ARCHIVE_URL="$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" \
    | grep -Eo 'https://[^"]+linux-x86_64\.tar\.gz' | head -n1)"
  if [[ -z "$ARCHIVE_URL" ]]; then
    echo "ERROR: No se encontró el paquete linux-x86_64.tar.gz en GitHub Releases." >&2
    exit 1
  fi
  curl -fsSL "$ARCHIVE_URL" -o "$TMPDIR/readerfast.tar.gz"
  tar -xzf "$TMPDIR/readerfast.tar.gz" -C "$TMPDIR"
  BUNDLE_DIR="$(find "$TMPDIR" -maxdepth 2 -name readerfast -type f -printf '%h\n' | head -n1)"
  install -m 755 "$BUNDLE_DIR/readerfast" "$BIN_DIR/readerfast"
  if [[ -d "$BUNDLE_DIR/piper" ]]; then
    rm -rf "$DATA_DIR/piper"
    cp -a "$BUNDLE_DIR/piper" "$DATA_DIR/piper"
    chmod +x "$DATA_DIR/piper/piper"
  fi
  if [[ -f "$BUNDLE_DIR/icon.png" ]]; then
    install -m 644 "$BUNDLE_DIR/icon.png" "$ICONS_DIR/readerfast.png"
  fi
fi

# 2. Descargar voz española por defecto si no está ya instalada
VOICE_DIR="$DATA_DIR/voices"
LEGACY_VOICE_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/luifstec-reader/voices"
VOICE="es_MX-claude-high"
VOICE_URL="https://huggingface.co/rhasspy/piper-voices/resolve/main/es/es_MX/claude/high"

if [[ ! -f "$VOICE_DIR/$VOICE.onnx" && ! -f "$LEGACY_VOICE_DIR/$VOICE.onnx" ]]; then
  echo "Descargando voz en español ($VOICE)…"
  mkdir -p "$VOICE_DIR"
  curl -fsSL "$VOICE_URL/$VOICE.onnx.json" -o "$VOICE_DIR/$VOICE.onnx.json.part"
  mv "$VOICE_DIR/$VOICE.onnx.json.part" "$VOICE_DIR/$VOICE.onnx.json"
  curl -fsSL "$VOICE_URL/$VOICE.onnx" -o "$VOICE_DIR/$VOICE.onnx.part"
  mv "$VOICE_DIR/$VOICE.onnx.part" "$VOICE_DIR/$VOICE.onnx"
fi

# 3. Crear acceso directo en el menú de aplicaciones
ICON_NAME="readerfast"
[[ -f "$ICONS_DIR/readerfast.png" ]] || ICON_NAME="audio-x-generic"

cat > "$APPS_DIR/readerfast.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=ReaderFast
Comment=Lector ultrarrápido de PDF, fotos (OCR) y texto en voz alta
Exec=$BIN_DIR/readerfast %f
Icon=$ICON_NAME
Terminal=false
Categories=AudioVideo;Audio;Office;
MimeType=application/pdf;text/plain;image/png;image/jpeg;
StartupNotify=true
EOF

command -v update-desktop-database >/dev/null && update-desktop-database "$APPS_DIR" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -f -t "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor" >/dev/null 2>&1 || true

echo ""
echo "ReaderFast instalado correctamente."
echo "  Ejecutable : $BIN_DIR/readerfast"
echo "  Acceso menú: $APPS_DIR/readerfast.desktop"
echo "Ejecuta 'readerfast' o ábrelo desde tu menú de aplicaciones."
