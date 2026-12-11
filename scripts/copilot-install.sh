#!/bin/sh
# Instala o build local do fork em /Applications e deixa a transcrição no
# Whisper large-v3-turbo (melhor que o Parakeet em PT-BR no teste de 2026-12-11).
#
# Uso, com o Meetily FECHADO (bandeja -> Quit):   scripts/copilot-install.sh
# Antes: cd frontend && npx -y pnpm@9.15.9 exec tauri build --bundles app -- --features coreml
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUNDLE="$ROOT/target/release/bundle/macos/meetily.app"
DATA="$HOME/Library/Application Support/com.meetily.ai"
MODEL="$DATA/models/ggml-large-v3-turbo.bin"

if pgrep -f "meetily.app/Contents/MacOS/meetily" >/dev/null; then
  echo "O Meetily está aberto. Termine a gravação, feche pela bandeja (Quit) e rode de novo." >&2
  exit 1
fi
[ -d "$BUNDLE" ] || { echo "Build não encontrado em $BUNDLE" >&2; exit 1; }

ditto "$BUNDLE" /Applications/meetily.app
echo "App instalado em /Applications/meetily.app"

if [ -f "$MODEL" ]; then
  sqlite3 "$DATA/meeting_minutes.sqlite" \
    "UPDATE transcript_settings SET provider='localWhisper', model='large-v3-turbo';"
  echo "Transcrição: Whisper large-v3-turbo"
else
  echo "Modelo $MODEL não encontrado: a transcrição continua como está." >&2
fi

open /Applications/meetily.app
