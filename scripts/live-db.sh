#!/usr/bin/env bash
# Real, disposable databases on a GitHub-hosted VM. Credentials stay off argv.
set -euo pipefail
tmp=$(mktemp -d)
cleanup() {
  for id in "$tmp"/*.cid; do
    if [[ -s $id ]]; then docker rm -fv "$(<"$id")" >/dev/null; fi
  done
  rm -r "$tmp"
}
trap cleanup EXIT

db_pass=$(openssl rand -hex 16)
export POSTGRES_PASSWORD="$db_pass" MYSQL_ROOT_PASSWORD="$db_pass"
docker run --cidfile "$tmp/pg.cid" -d -p 127.0.0.1:5432:5432 -e POSTGRES_PASSWORD -e POSTGRES_DB=app postgres:18 &
pg_pid=$!
docker run --cidfile "$tmp/my.cid" -d -p 127.0.0.1:3306:3306 -e MYSQL_ROOT_PASSWORD -e MYSQL_DATABASE=app \
  mysql:8.4@sha256:24989179f58856db763f418010c1169fecc944e3ec1ea7e921572d83eb070f70
wait "$pg_pid"
unset POSTGRES_PASSWORD MYSQL_ROOT_PASSWORD
export PGPASSWORD="$db_pass" MYSQL_PWD="$db_pass"
pg=(psql -h 127.0.0.1 -U postgres -d app -v ON_ERROR_STOP=1)
my=(mysql -h 127.0.0.1 -uroot app)
# Both images finish initialization over local sockets before enabling TCP.
ready() {
  local deadline=$((SECONDS + 100))
  until "$@" >/dev/null 2>&1; do
    (( SECONDS < deadline )) || { echo "$1 readiness timed out" >&2; return 1; }
    sleep 1
  done
}
ready "${pg[@]}" -c 'SELECT 1'
ready "${my[@]}" -e 'SELECT 1'

cat > "$tmp/schema.sql" <<'SQL'
create table orgs (id integer primary key, name varchar(100) not null);
create table users (id integer primary key, org_id integer, email varchar(200) not null unique, foreign key (org_id) references orgs(id));
create table posts (id integer primary key, author_id integer not null, title text, constraint posts_author foreign key (author_id) references users(id));
create index posts_author_idx on posts(author_id);
SQL
"${pg[@]}" -f "$tmp/schema.sql"
"${my[@]}" < "$tmp/schema.sql"
app_pass=$(openssl rand -hex 16)
app_pass="$app_pass" "${pg[@]}" <<'SQL'
\getenv app_pass app_pass
CREATE ROLE repomap_app LOGIN NOSUPERUSER NOBYPASSRLS PASSWORD :'app_pass';
GRANT SELECT ON ALL TABLES IN SCHEMA public TO repomap_app;
SQL
unset MYSQL_PWD PGPASSWORD
app=(psql -h 127.0.0.1 -U repomap_app -d app -tAc)
PGPASSWORD="$app_pass" "${app[@]}" 'select not rolsuper and not rolbypassrls from pg_roles where rolname=current_user' | grep -qx t

pg_host=127.0.0.1:5432/app
printf -v PG_URL '%s://%s:%s@%s' postgres repomap_app "$app_pass" "$pg_host"
printf -v MY_URL '%s://%s:%s@%s' mysql root "$db_pass" 127.0.0.1:3306/app
export PG_URL MY_URL
fixture=crates/repomap-core/tests/fixture
bad_pass=$(openssl rand -hex 16)
# Check all output for leaks before printing even part of it on a runner.
redacted() {
  local text
  text=$(cat "$@")
  [[ $text != *"$db_pass"* && $text != *"$app_pass"* && $text != *"$bad_pass"* ]]
}
for v in PG_URL MY_URL; do
  "$REPOMAP_BIN" db --url-env "$v" --json -C "$fixture" > "$tmp/schema.json" 2> "$tmp/err"
  "$REPOMAP_BIN" db posts --url-env "$v" -C "$fixture" > "$tmp/posts" 2>> "$tmp/err"
  redacted "$tmp/schema.json" "$tmp/posts" "$tmp/err"
  jq -e '.tables | map(select(.name=="posts"))[0].foreign_keys[0].ref_table == "users"' "$tmp/schema.json"
  jq -e '.tables | map(select(.name=="users"))[0].foreign_keys[0].ref_table == "orgs"' "$tmp/schema.json"
  grep -q author_id "$tmp/posts"
done
PGPASSWORD="$app_pass" "${app[@]}" "select count(*) from information_schema.tables where table_schema='public'" | grep -qx 3
printf -v bad_url '%s://%s:%s@%s' postgres repomap_app "$bad_pass" "$pg_host"
if BAD_URL="$bad_url" "$REPOMAP_BIN" db --url-env BAD_URL > "$tmp/err" 2>&1; then exit 1; fi
test -s "$tmp/err"
redacted "$tmp/err"
