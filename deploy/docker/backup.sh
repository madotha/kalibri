#!/bin/sh
# kalibri-backup: encrypted dumps of the Kalibri database, and their restore.
# The entrypoint of the backup image (deploy/docker/backup.Dockerfile); compose.yaml runs
# it as the `backup` service. POSIX sh (busybox ash).
#
#   run                       the service: a dump at the start when the newest one is older
#                             than a day, then one every day at BACKUP_HOUR:00 UTC
#   now                       one dump now (the database must be running)
#   check <file>              is the dump readable with this private key? (key on stdin)
#   restore [--replace] <file>
#                             restore the dump into the database (key on stdin); the app
#                             must be stopped. Only into an empty database, unless
#                             --replace: then the current state is first kept, encrypted,
#                             in before-restore/, and the database is emptied
#   recipients                the public keys the dumps are encrypted to
#   health                    exit 0 when the last dump worked and is less than 26 hours old
#
# Files, in the backup folder (/backup, BACKUP_PATH on the host):
#   daily/kalibri-YYYY-MM-DD.dump.age    the newest BACKUP_KEEP_DAILY (default 30)
#   monthly/kalibri-YYYY-MM.dump.age     the first dump of a month, the newest BACKUP_KEEP_MONTHLY (12)
#   before-restore/...                   the state before a `restore --replace`
# Each is `pg_dump --format=custom` piped straight into `age`: the dump exists in clear
# only inside the pipe, never on a disk, not even as a temporary file (the image's root
# file system is read-only and /tmp is in memory). The encrypted output goes to a hidden
# `.<name>.partial` next to its place and is renamed when it is complete; a failed or
# interrupted one is removed (at the latest at the next start). Files are mode 0600.
#
# Recipients: KALIBRI_BACKUP_RECIPIENTS (age public keys, comma-separated), else
# /secrets/backup_recipient (made by `init` together with the private key
# secrets/backup_identity, which this container cannot read).
# The private key is given only on standard input, held in memory, and never logged.
set -eu
set -o pipefail

DIR=/backup
SECRETS=/secrets
PREFIX=kalibri
HEADER='age-encryption.org/v1'
RECIPIENTS_FILE=/tmp/recipients
STATUS=/tmp/backup-status
umask 077

log() { echo "backup: $*"; }
die() { echo "backup: $*" >&2; exit 1; }

# The partial file being written, removed on failure and on stop.
PARTIAL=""
drop_partial() {
  [ -z "$PARTIAL" ] || rm -f -- "$PARTIAL"
  PARTIAL=""
}
trap 'drop_partial; exit 143' TERM
trap 'drop_partial; exit 130' INT

settings() {
  HOUR="${BACKUP_HOUR:-3}"
  KEEP_DAILY="${BACKUP_KEEP_DAILY:-30}"
  KEEP_MONTHLY="${BACKUP_KEEP_MONTHLY:-12}"
  case "$HOUR" in [0-9] | 1[0-9] | 2[0-3]) ;; *) die "BACKUP_HOUR must be an hour from 0 to 23 (UTC), not '$HOUR'" ;; esac
  case "$KEEP_DAILY" in '' | *[!0-9]* | 0) die "BACKUP_KEEP_DAILY must be a number of at least 1, not '$KEEP_DAILY'" ;; esac
  case "$KEEP_MONTHLY" in '' | *[!0-9]*) die "BACKUP_KEEP_MONTHLY must be a number (0: no monthly dumps), not '$KEEP_MONTHLY'" ;; esac
  HOUR=$((HOUR + 0)) KEEP_DAILY=$((KEEP_DAILY + 0)) KEEP_MONTHLY=$((KEEP_MONTHLY + 0))
}

# The database password: PGPASSWORD, DB_PASSWORD, else secrets/db_password.
password() {
  if [ -z "${PGPASSWORD:-}" ]; then
    if [ -n "${DB_PASSWORD:-}" ]; then
      PGPASSWORD="$DB_PASSWORD"
    elif [ -r "$SECRETS/db_password" ]; then
      PGPASSWORD="$(cat "$SECRETS/db_password")"
    else
      die "no database password: set DB_PASSWORD, or mount secrets/ with db_password"
    fi
  fi
  export PGPASSWORD
}

# Writes the recipients (public keys) to $RECIPIENTS_FILE, in memory, and checks them.
recipients() {
  if [ -n "${KALIBRI_BACKUP_RECIPIENTS:-}" ]; then
    RECIPIENTS_FROM=KALIBRI_BACKUP_RECIPIENTS
    printf '%s\n' "$KALIBRI_BACKUP_RECIPIENTS" | tr ',' '\n' > "$RECIPIENTS_FILE"
  elif [ -r "$SECRETS/backup_recipient" ]; then
    RECIPIENTS_FROM=secrets/backup_recipient
    cat "$SECRETS/backup_recipient" > "$RECIPIENTS_FILE"
  else
    die "no key to encrypt the dumps to: set KALIBRI_BACKUP_RECIPIENTS, or let init make a key pair (secrets/backup_recipient)"
  fi
  # One key per line, without blanks and comments.
  sed -e 's/#.*//' -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' -e '/^$/d' "$RECIPIENTS_FILE" > "$RECIPIENTS_FILE.new"
  mv -f "$RECIPIENTS_FILE.new" "$RECIPIENTS_FILE"
  [ -s "$RECIPIENTS_FILE" ] || die "$RECIPIENTS_FROM holds no public key"
  # A private key given by mistake would be the one thing that opens the dumps.
  if grep -q 'AGE-SECRET-KEY-' "$RECIPIENTS_FILE"; then
    rm -f "$RECIPIENTS_FILE"
    die "$RECIPIENTS_FROM holds a PRIVATE key (AGE-SECRET-KEY-...): give its public key (age1...) instead, and keep the private key away from this server"
  fi
  # age's own message names the problem (a key that is not one, or post-quantum and
  # classic keys mixed); it holds public keys only.
  if ! err="$(printf '' | age -R "$RECIPIENTS_FILE" 2>&1 >/dev/null)"; then
    die "$RECIPIENTS_FROM: $(printf '%s\n' "$err" | grep -m 1 'error' || echo 'not every entry is an age public key (age1...)')"
  fi
  RECIPIENTS_COUNT="$(grep -c . "$RECIPIENTS_FILE")"
}

# encrypt_dump <target>: pg_dump piped into age, into a partial file next to the target,
# renamed when complete and when it starts with the age header.
encrypt_dump() {
  PARTIAL="$(dirname "$1")/.$(basename "$1").partial"
  rm -f -- "$PARTIAL"
  if pg_dump --format=custom --no-password | age -R "$RECIPIENTS_FILE" -o "$PARTIAL" \
    && [ "$(head -c ${#HEADER} "$PARTIAL")" = "$HEADER" ]; then
    mv -f -- "$PARTIAL" "$1"
    PARTIAL=""
    return 0
  fi
  drop_partial
  return 1
}

# copy_encrypted <from> <to>: a copy of an encrypted file, through a partial file too.
copy_encrypted() {
  PARTIAL="$(dirname "$2")/.$(basename "$2").partial"
  if cp -- "$1" "$PARTIAL" && mv -f -- "$PARTIAL" "$2"; then
    PARTIAL=""
    return 0
  fi
  drop_partial
  return 1
}

# prune <folder> <how many to keep>: deletes the oldest dumps (the names sort by date).
prune() {
  ls -1 "$1"/"$PREFIX"-*.dump.age 2>/dev/null | sort -r | tail -n +"$(($2 + 1))" | while IFS= read -r old; do
    rm -f -- "$old" && log "removed ${old#"$DIR"/} (older than the newest $2)"
  done
}

kib() { echo "$(( ($(stat -c %s "$1") + 1023) / 1024 )) KiB"; }

dump() {
  day="$(date -u +%Y-%m-%d)"
  month="$(date -u +%Y-%m)"
  began="$(date +%s)"
  mkdir -p "$DIR/daily" "$DIR/monthly"
  target="$DIR/daily/$PREFIX-$day.dump.age"
  if ! encrypt_dump "$target"; then
    echo "failed $(date -u +%s)" > "$STATUS"
    echo "backup: FAILED: no dump written (see the lines above)" >&2
    return 1
  fi
  log "wrote ${target#"$DIR"/} ($(kib "$target"), $(($(date +%s) - began)) s, encrypted to $RECIPIENTS_COUNT key(s) from $RECIPIENTS_FROM)"
  if [ "$KEEP_MONTHLY" -gt 0 ]; then
    monthly="$DIR/monthly/$PREFIX-$month.dump.age"
    if [ ! -e "$monthly" ]; then
      copy_encrypted "$target" "$monthly" && log "kept it as ${monthly#"$DIR"/}" || echo "backup: could not write ${monthly#"$DIR"/}" >&2
    fi
  fi
  prune "$DIR/daily" "$KEEP_DAILY"
  prune "$DIR/monthly" "$KEEP_MONTHLY"
  echo "ok $(date -u +%s)" > "$STATUS"
}

# pause <seconds>: sleeps in the background, so that a stop signal is handled at once.
pause() {
  sleep "$1" &
  wait $! || true
}

# Waits until the database accepts connections over the network (at most 3 minutes). At
# its very first start the database image runs a temporary server on its socket only,
# which its health check already counts as ready.
wait_for_db() {
  i=0
  while [ "$i" -lt 90 ]; do
    pg_isready -q && return 0
    pause 2
    i=$((i + 1))
  done
  echo "backup: the database does not answer (pg_isready)" >&2
  return 1
}

# A dump, and two more tries 10 minutes apart when it fails (a restarting database).
dump_with_retries() {
  tries=0
  while ! { wait_for_db && dump; }; do
    tries=$((tries + 1))
    [ "$tries" -lt 3 ] || return 1
    echo "backup: trying again in 10 minutes ($tries of 2)" >&2
    pause 600
  done
}

# A daily dump younger than <minutes> exists. (No pipe into `grep -q`: with pipefail, find
# killed by SIGPIPE after grep's first match would fail the test whenever two dumps are recent.)
recent_dump() {
  [ -d "$DIR/daily" ] && [ -n "$(find "$DIR/daily" -name "$PREFIX-*.dump.age" -mmin -"$1")" ]
}

run() {
  settings
  password
  recipients
  [ -w "$DIR" ] || die "the backup folder (BACKUP_PATH) is not writable for uid $(id -u); init gives it to 70:70"
  # Left by an interrupted dump (encrypted, but incomplete).
  find "$DIR" -name '.*.partial' -type f -exec rm -f -- {} + 2>/dev/null || true
  log "encrypting to $RECIPIENTS_COUNT key(s) from $RECIPIENTS_FROM; daily at $(printf '%02d' "$HOUR"):00 UTC; keeping $KEEP_DAILY daily and $KEEP_MONTHLY monthly dumps"
  if ! recent_dump 1440; then
    log "no dump from the last 24 hours: one now"
    dump_with_retries || true
  fi
  while true; do
    now="$(date -u +%s)"
    # Seconds until the next HOUR:00 UTC (busybox date: an explicit format).
    next="$(date -u -d "$(date -u +%Y-%m-%d) $(printf '%02d' "$HOUR"):00:00" +%s)"
    [ "$next" -gt "$now" ] || next=$((next + 86400))
    pause "$((next - now))"
    dump_with_retries || true
  done
}

health() {
  if [ "$(cut -d' ' -f1 "$STATUS" 2>/dev/null || true)" = failed ]; then
    echo "the last dump failed (docker compose logs backup)"
    exit 1
  fi
  recent_dump $((26 * 60)) || { echo "no dump from the last 26 hours"; exit 1; }
  echo "ok"
}

# The dump file named on the command line: inside the backup folder, encrypted.
dump_file() {
  FILE="$1"
  case "$FILE" in
    "$DIR"/*) ;;
    /*) die "the file must be inside the backup folder (BACKUP_PATH), e.g. daily/$PREFIX-$(date -u +%Y-%m-%d).dump.age" ;;
    *) [ -e "$DIR/$FILE" ] || [ "${FILE#backup/}" = "$FILE" ] || FILE="${FILE#backup/}"; FILE="$DIR/$FILE" ;;
  esac
  case "$FILE" in *..*) die "the file name must not contain '..'" ;; esac
  [ -f "$FILE" ] || die "no such file in the backup folder: ${FILE#"$DIR"/}"
  [ -r "$FILE" ] || die "cannot read ${FILE#"$DIR"/} as uid $(id -u)"
  [ "$(head -c ${#HEADER} "$FILE")" = "$HEADER" ] || die "${FILE#"$DIR"/} is not an age-encrypted dump"
}

# The private key, from standard input, into memory only.
read_identity() {
  [ ! -t 0 ] || die "give the private key on standard input, e.g. ... < kalibri-backup-key.txt (with docker compose run -T)"
  IDENTITY="$(cat)"
  case "$IDENTITY" in
    *AGE-SECRET-KEY-1* | *AGE-SECRET-KEY-PQ-1*) ;;
    *) die "standard input holds no age private key (a line AGE-SECRET-KEY-...)" ;;
  esac
}

decrypt() { printf '%s\n' "$IDENTITY" | age -d -i - -- "$1"; }

# Reads the rest of standard input after <command> ends, and exits with its status. pg_restore
# can stop before the end of the archive (--list stops after the table of contents): without
# this, age would be killed by SIGPIPE, which pipefail turns into a failure for any dump bigger
# than a pipe's buffer; and reading to the end lets age check the whole file.
drain_after() {
  status=0
  "$@" || status=$?
  cat >/dev/null
  return "$status"
}

# How many entries (tables, data, indexes ...) the archive lists; fails when it cannot be read.
entries() {
  list="$(decrypt "$1" | drain_after pg_restore --list)" || return 1
  printf '%s\n' "$list" | grep -c -v -e '^;' -e '^$'
}

check() {
  [ $# -eq 1 ] || die "usage: check <file>   (the private key on standard input)"
  dump_file "$1"
  read_identity
  n="$(entries "$FILE")" || die "cannot read ${FILE#"$DIR"/}: the key does not open it, or the file is damaged"
  log "readable: ${FILE#"$DIR"/} ($n entries, $(kib "$FILE"))"
}

sql() { # <database> <query>
  psql -X -q -A -t -v ON_ERROR_STOP=1 -v db="$PGDATABASE" -d "$1" -c "$2"
}

restore() {
  replace=0
  file=""
  for arg in "$@"; do
    case "$arg" in
      --replace) replace=1 ;;
      -*) die "unknown option: $arg" ;;
      *) [ -z "$file" ] || die "usage: restore [--replace] <file>"; file="$arg" ;;
    esac
  done
  [ -n "$file" ] || die "usage: restore [--replace] <file>   (the private key on standard input)"
  dump_file "$file"
  read_identity
  password
  : "${PGDATABASE:?PGDATABASE is not set}"
  name="${FILE#"$DIR"/}"

  # 1. The key opens it, and the archive is whole. Nothing is changed before this.
  n="$(entries "$FILE")" || die "cannot read $name: the key does not open it, or the file is damaged. Nothing was changed"
  log "$name is readable ($n entries)"

  # 2. Nobody else uses the database.
  users="$(printf "SELECT count(*) FROM pg_stat_activity WHERE datname = :'db' AND pid <> pg_backend_pid()" | psql -X -q -A -t -v ON_ERROR_STOP=1 -v db="$PGDATABASE" -d postgres)" \
    || die "cannot reach the database server"
  [ "$users" = 0 ] || die "the database is in use ($users connections): stop the app first (docker compose stop app). Nothing was changed"

  # 3. Only into an empty database.
  exists="$(printf "SELECT count(*) FROM pg_database WHERE datname = :'db'" | psql -X -q -A -t -v ON_ERROR_STOP=1 -v db="$PGDATABASE" -d postgres)"
  tables=0
  if [ "$exists" = 1 ]; then
    tables="$(sql "$PGDATABASE" "SELECT count(*) FROM pg_tables WHERE schemaname NOT IN ('pg_catalog', 'information_schema')")"
  fi
  if [ "$tables" != 0 ]; then
    [ "$replace" = 1 ] || die "the database is not empty ($tables tables). A restore replaces everything in it: add --replace (the current state is kept first, encrypted, in before-restore/). Nothing was changed"
    recipients
    mkdir -p "$DIR/before-restore"
    keep="$DIR/before-restore/$PREFIX-$(date -u +%Y-%m-%dT%H%M%SZ).dump.age"
    encrypt_dump "$keep" || die "could not keep the current state; nothing was changed"
    log "kept the current state in ${keep#"$DIR"/} (encrypted to $RECIPIENTS_COUNT key(s) from $RECIPIENTS_FROM)"
    dropdb --maintenance-db=postgres --force -- "$PGDATABASE" || die "could not empty the database"
    exists=0
  fi
  if [ "$exists" != 1 ]; then
    createdb --maintenance-db=postgres -- "$PGDATABASE" || die "could not create the database $PGDATABASE"
  fi

  # 4. All or nothing.
  if ! decrypt "$FILE" | drain_after pg_restore --dbname="$PGDATABASE" --single-transaction --exit-on-error --no-owner --no-privileges; then
    echo "backup: the restore of $name FAILED; the database is empty again (all or nothing)." >&2
    [ -z "${keep:-}" ] || echo "backup: the state from before is in ${keep#"$DIR"/}: restore that one with --replace" >&2
    exit 1
  fi
  tables="$(sql "$PGDATABASE" "SELECT count(*) FROM pg_tables WHERE schemaname NOT IN ('pg_catalog', 'information_schema')")"
  log "restored $name: $tables tables. Start the app now (docker compose up -d); it updates the database if it is newer"
}

cmd="${1:-run}"
[ $# -eq 0 ] || shift
case "$cmd" in
  run) run ;;
  now)
    settings
    password
    recipients
    dump
    ;;
  check) check "$@" ;;
  restore) restore "$@" ;;
  recipients)
    recipients
    cat "$RECIPIENTS_FILE"
    ;;
  health) health ;;
  help | -h | --help) sed -n '2,/^set -eu$/{/^set -eu$/d;s/^# \{0,1\}//;p;}' "$0" ;;
  *) die "unknown command: $cmd (run, now, check, restore, recipients, health, help)" ;;
esac
