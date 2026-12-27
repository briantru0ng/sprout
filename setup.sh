#!/usr/bin/env bash
# writes .env with a fresh encryption key plus your plaid keys, or settings for the demo.
set -euo pipefail

# everything created here is readable by you alone
umask 077
cd "$(dirname "$0")"

# stops with a message
fail() {
  echo "❌ ERROR: $1" >&2
  exit 1
}

# a new key would make everything already stored unreadable
[[ -e .env ]] && fail ".env already exists, refusing to replace its key"
command -v openssl > /dev/null || fail "openssl is missing"

key="$(openssl rand -hex 32)"

read -rp "plaid environment: production, sandbox, or demo for made-up data [production]: " plaid_env
plaid_env="${plaid_env:-production}"
[[ "$plaid_env" =~ ^(production|sandbox|demo)$ ]] || fail "type production, sandbox or demo"

if [[ "$plaid_env" == demo ]]; then
  cat > .env <<ENV
# on shows made-up data and uses no real accounts. for the real thing, delete this file
# and run ./setup.sh again
DEMO=on
SPROUT_KEY=$key
PUBLIC_URL=http://localhost:3000
TZ=America/New_York
ENV
  echo "✅ SUCCESS: wrote .env for the demo"
  echo "🔗 NEXT: run sudo docker compose up -d --build, open http://localhost:3000 and sign in with 000000"
  exit
fi

read -rp "app address, like https://maple.tail1234.ts.net: " public_url
[[ "$public_url" =~ ^https://[a-z0-9.-]+\.ts\.net/?$ ]] || fail "that isn't an https://….ts.net address"
read -rp "your tailscale login (the email it shows): " login
[[ "$login" =~ ^[^[:space:],\$]+@[^[:space:],\$]+$ ]] || fail "that doesn't look like a tailscale login"

# prompted rather than passed as arguments, to stay out of shell history
read -rp "plaid client_id: " client_id
read -rsp "plaid $plaid_env secret (hidden): " secret
echo
# plaid keys are plain alphanumerics, so anything else is a bad paste
for value in "$client_id" "$secret"; do
  [[ "$value" =~ ^[A-Za-z0-9]+$ ]] || fail "that plaid value is empty or has unexpected characters"
done

read -rp "ollama address for ai sorting, like http://100.64.0.5:11434 (enter to skip): " ollama_url
if [[ -n "$ollama_url" ]]; then
  [[ "$ollama_url" =~ ^https?://[][A-Za-z0-9.:-]+/?$ ]] || fail "that doesn't look like http://address:11434"
  read -rp "ollama model [qwen3.5:9b]: " ollama_model
  ollama_model="${ollama_model:-qwen3.5:9b}"
  [[ "$ollama_model" =~ ^[A-Za-z0-9._:/-]+$ ]] || fail "that model name has unexpected characters"
fi

cat > .env <<ENV
# on shows made-up data instead of your accounts
DEMO=off
SPROUT_KEY=$key
PUBLIC_URL=${public_url%/}
ALLOWED_LOGINS=$login
# people who get a private space of their own, separated by commas
SEPARATE_LOGINS=
PLAID_ENV=$plaid_env
PLAID_CLIENT_ID=$client_id
PLAID_SECRET=$secret
SYNC_TIME=02:00
TZ=America/New_York
OLLAMA_URL=$ollama_url
OLLAMA_MODEL=${ollama_model:-}
ENV

echo "✅ SUCCESS: wrote .env. save a copy in vaultwarden now: without its key, all your history is lost"
echo "🔗 NEXT: allow ${public_url%/}/connect as a redirect uri in plaid's dashboard"
echo "🔑 THEN: once it's running, set up your sign-in with: sudo docker compose exec sprout sprout enroll $login"
