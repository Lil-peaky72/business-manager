#!/usr/bin/env bash
# Runs the two files that a customer pastes into Supabase on Supabase's own
# programs, in Docker, for the checks. Nothing here reaches supabase.com.
#
#   bash scripts/local-supabase.sh <empty folder>
#
# Service:  http://127.0.0.1:54321/functions/v1/bm
# Database: postgres://postgres:postgres@127.0.0.1:54322/postgres
set -euo pipefail
files=$(cd "$(dirname "$0")/../server/supabase" && pwd)
mkdir -p "$1/supabase/functions/bm"
cp "$files/2-function.ts" "$1/supabase/functions/bm/index.ts"
cat > "$1/supabase/config.toml" <<'END'
project_id = "bm"
[functions.bm]
verify_jwt = false
END
cd "$1"
npx --yes supabase@3.8.0 start --exclude gotrue,realtime,storage-api,imgproxy,mailpit,postgrest,postgres-meta,studio,logflare,vector,supavisor
psql "postgres://postgres:postgres@127.0.0.1:54322/postgres" --quiet --set ON_ERROR_STOP=1 --file "$files/1-database.sql"
# As the customer does: the first visit makes the key of the service.
curl --fail --silent --show-error --retry 30 --retry-delay 2 --retry-all-errors http://127.0.0.1:54321/functions/v1/bm
echo
