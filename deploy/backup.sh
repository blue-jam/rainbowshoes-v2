#!/bin/bash
set -eu

: "${B2_KEY_ID:?B2_KEY_ID is required}"
: "${B2_APPLICATION_KEY:?B2_APPLICATION_KEY is required}"
: "${B2_BUCKET:?B2_BUCKET is required}"

cat > /tmp/rclone.conf <<EOF
[b2]
type = b2
account = ${B2_KEY_ID}
key = ${B2_APPLICATION_KEY}
EOF
chmod 0600 /tmp/rclone.conf

dump_database() {
    local stamp
    stamp="$(date -u +%Y%m%dT%H%M%SZ)"
    local dump="/tmp/rainbowshoes-${stamp}.dump"
    local target="daily/rainbowshoes-${stamp}.dump"

    echo "Starting database dump ${stamp}"
    if pg_dump -h "${PGHOST:-postgres}" -U "${PGUSER:-rainbowshoes}" \
        -d "${PGDATABASE:-rainbowshoes}" -Fc -f "${dump}"; then
        echo "Database dump completed"
    else
        echo "Database dump failed" >&2
        rm -f "${dump}"
        return 1
    fi

    if rclone --config /tmp/rclone.conf copyto "${dump}" "b2:${B2_BUCKET}/${target}" \
        --stats 0 --stats-one-line; then
        echo "Database dump uploaded to b2:${B2_BUCKET}/${target}"
        touch /tmp/backup-success
        rm -f "${dump}"
        return 0
    fi

    echo "Database dump upload failed" >&2
    rm -f "${dump}"
    return 1
}

while true; do
    if [[ "$(date +%H:%M)" == "04:00" ]]; then
        today="$(date +%Y-%m-%d)"
        if [[ ! -e "/tmp/last-backup-date" ]] ||
            [[ "$(cat /tmp/last-backup-date)" != "${today}" ]]; then
            if dump_database; then
                printf '%s\n' "${today}" > /tmp/last-backup-date
            fi
        fi
    fi
    sleep 60
done
