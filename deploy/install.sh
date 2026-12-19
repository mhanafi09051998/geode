#!/usr/bin/env bash
set -euo pipefail

APP_DIR="${GEODE_DIR:-/opt/geode}"
REPO_URL="${GEODE_REPO:-https://github.com/mhanafi09051998/geode.git}"

if [[ "${EUID:-$(id -u)}" -ne 0 ]]; then
  echo "Run this installer as root (sudo bash)." >&2
  exit 1
fi

command -v docker >/dev/null 2>&1 || {
  apt-get update
  apt-get install -y --no-install-recommends curl ca-certificates git
  curl -fsSL https://get.docker.com | sh
}

if [[ ! -d "$APP_DIR/.git" ]]; then
  git clone --depth 1 "$REPO_URL" "$APP_DIR"
else
  git -C "$APP_DIR" pull --ff-only
fi

cd "$APP_DIR"

if [[ ! -f .env ]]; then
  read -r -p "Domain for Geode (e.g. drive.example.com): " DOMAIN
  read -r -p "SMTP host (e.g. smtp.example.com, leave blank to configure later): " SMTP_HOST
  read -r -p "SMTP port [465]: " SMTP_PORT
  SMTP_PORT="${SMTP_PORT:-465}"
  read -r -p "SMTP username: " SMTP_USER
  read -r -s -p "SMTP password: " SMTP_PASS
  echo ""
  read -r -p "SMTP from (e.g. Geode <noreply@${DOMAIN}>): " SMTP_FROM
  SMTP_FROM="${SMTP_FROM:-Geode <noreply@${DOMAIN}>}"
  cat > .env <<EOF
GEODE_DOMAIN=${DOMAIN}
GEODE_PUBLIC_URL=https://${DOMAIN}
GEODE_PORT=8080
GEODE_HOST_BIND=127.0.0.1
GEODE_DEFAULT_QUOTA_MB=15360
SMTP_HOST=${SMTP_HOST}
SMTP_PORT=${SMTP_PORT}
SMTP_USER=${SMTP_USER}
SMTP_PASS=${SMTP_PASS}
SMTP_FROM=${SMTP_FROM}
EOF
  chmod 600 .env
fi

read -r -p "Enable bundled Caddy reverse proxy on ports 80/443? [y/N]: " USE_CADDY
if [[ "${USE_CADDY,,}" == "y" ]]; then
  docker compose --profile caddy up -d --build
else
  docker compose up -d --build
fi

echo "Geode is running. Point your DNS A record to this server and check /api/health."
