#!/bin/sh
# Fails if an existing migration was modified or deleted, or if a migration
# filename does not follow the naming convention.
#
#   scripts/check-migrations.sh [base-ref]
#
# `base-ref` defaults to origin/main. In CI it is passed explicitly.
#
# Why this exists: sqlx records a checksum per applied migration and refuses to
# start when one changes ("migration 1 was previously applied but has been
# modified"). That is a good safety net, but it only fires when a new build
# meets an existing database — by which point the change is already merged.
# Catching it in review is far cheaper than discovering it during an upgrade.
set -eu

base="${1:-origin/main}"

if ! git rev-parse --verify --quiet "$base^{commit}" >/dev/null 2>&1; then
    echo "Cannot resolve base ref '$base'." >&2
    echo "Refusing to pass without comparing against something." >&2
    exit 1
fi

status=0

# Modified, deleted or renamed entries under migrations/ that exist in the base.
# A rename is reported as R (and often also as D+A) and is caught by the D.
changed=$(git diff --name-status --diff-filter=MDR "$base"...HEAD -- migrations/ || true)

if [ -n "$changed" ]; then
    echo "Existing migrations must never change once they have been applied." >&2
    echo "" >&2
    echo "$changed" | while IFS= read -r line; do
        echo "  $line" >&2
    done
    echo "" >&2
    echo "Add a new numbered migration instead. sqlx stores a checksum of every" >&2
    echo "applied migration and will refuse to start against an existing database" >&2
    echo "if one changes." >&2
    status=1
fi

# Every migration present now must be NNNN_lower_snake_case.sql. This catches
# files that sqlx would silently ignore, such as one named 5-fix.sql.
invalid=$(git ls-files migrations/ | while IFS= read -r path; do
    name=$(basename "$path")
    case "$name" in
        [0-9][0-9][0-9][0-9]_*.sql) ;;
        *) echo "  $path" ;;
    esac
done)

if [ -n "$invalid" ]; then
    echo "" >&2
    echo "Migration filenames must look like 000N_short_description.sql:" >&2
    echo "$invalid" >&2
    status=1
fi

if [ "$status" -ne 0 ]; then
    exit 1
fi

echo "migrations are append-only and correctly named"
