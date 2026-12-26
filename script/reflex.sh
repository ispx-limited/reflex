#!/bin/sh
# shellcheck disable=SC2086 # lines are split into words on purpose, with globbing off (set -f)
# reflex for a gateway that can run neither the container nor the binary.
#
# It runs what the packs' recipe names, with the gateway's own tools, and
# sends the output as it was to `reflex receive` on the ISP's side, which
# turns it into the agent's own report. It probes nothing itself.
#
#   reflex.sh CONFIG
#
# CONFIG holds "key value" lines, read, never executed. The cpecontainers
# loader writes it; anything else may.
#
#   report URL      where to send, the receiver
#   credential C    this gateway's own credential
#   device ID       the gateway's serial number
#   recipe FILE     what to collect
#   state DIR       where files are kept (default /tmp/reflex), in memory
#   window SECONDS  how often to report (default 300)
#   model, firmware as the gateway names itself
#
# POSIX sh with busybox. Nothing in the recipe passes through a shell: a
# command runs with its arguments as written, and a line holding a shell
# metacharacter is refused.

VERSION=0.8.0 # x-release-please-version

umask 077
CONF=$1
case $CONF in /*) ;; *) CONF=$PWD/$CONF ;; esac
conf() { sed -n "s/^$1 //p" "$CONF" 2>/dev/null | head -n 1; }
log() { echo "reflex: $*" >&2; logger -t reflex "$*" 2>/dev/null; }
die() { log "$*"; exit 1; }

REPORT=$(conf report)
DEVICE=$(conf device)
RECIPE=$(conf recipe)
STATE=$(conf state)
STATE=${STATE:-/tmp/reflex}
WINDOW=$(conf window)
WINDOW=${WINDOW:-300}
case $WINDOW in *[!0-9]*) die "window must be seconds" ;; esac
[ "$WINDOW" -ge 10 ] || die "window must be 10 seconds or more"
[ -n "$REPORT" ] && [ -n "$DEVICE" ] || die "$CONF needs report and device"
case $RECIPE in /*) ;; *) RECIPE=$PWD/$RECIPE ;; esac
mkdir -p "$STATE" && cd "$STATE" || exit 1

[ "$(head -n 1 "$RECIPE" 2>/dev/null)" = "cpecontainers-recipe 1" ] || die "no version 1 recipe at $RECIPE"
RNAME=$(sed -n 's/^name //p' "$RECIPE" | head -n 1)
RSUM=$( (sha256sum "$RECIPE" 2>/dev/null || openssl dgst -sha256 -r "$RECIPE" 2>/dev/null) | cut -d' ' -f1)
LIMIT=$(sed -n 's/^limit //p' "$RECIPE" | head -n 1)
case $LIMIT in ''|*[!0-9]*) LIMIT=65536 ;; esac

# Expands the recipe into items, one a line: ID EVERY TIMEOUT KIND ARG...
# A line with ${VAR} becomes one item per value of VAR.
expand() {
    set -f
    while read -r word rest; do
        [ "$word" = optional ] && { word=${rest%% *}; rest=${rest#* }; }
        case $word in
            each)
                set -- $rest
                var=$1 how=$2; shift 2
                case $var in ''|[!A-Za-z_]*|*[!A-Za-z0-9_]*) log "bad variable name: $var"; exit 1 ;; esac
                found=
                if [ "$how" = list ]; then found="$*"
                elif [ "$how" = match ]; then
                    part=$(( $2 + 1 ))
                    set +f
                    for p in $1; do [ -e "$p" ] && found="$found $(echo "$p" | cut -d/ -f$part)"; done
                    set -f
                fi
                # What a gateway names an interface is not to be trusted
                # with the rest of the line.
                vals=
                for v in $found; do
                    case $v in *[!A-Za-z0-9._-]*) ;; *) vals="$vals $v" ;; esac
                done
                eval "each_$var=\"\$vals\""
                ;;
            run|read|follow)
                set -- $rest
                if [ "$word" = run ]; then id=$1 every=$2 to=$3; shift 3
                else id=$1 every=$2 to=0; shift 2; fi
                line="$id $every $to $word $*"
                # shellcheck disable=SC2016 # a literal ${VAR} is what is looked for
                var=$(echo "$line" | sed -n 's/.*\${\([A-Za-z_][A-Za-z0-9_]*\)}.*/\1/p')
                if [ -z "$var" ]; then echo "$line"
                else
                    eval "vals=\$each_$var"
                    for v in $vals; do echo "$line" | sed "s/\${$var}/$v/g"; done
                fi
                ;;
        esac
    done < "$RECIPE"
    set +f
}

# Lists the items afresh: an interface may have come up since.
discover() {
    expand > items
    while read -r line; do
        case $line in
            *[\;\|\&\`\$\(\)\<\>]*) die "refusing recipe line: $line" ;;
        esac
        set -f; set -- $line; set +f
        case "$2$3" in *[!0-9]*) die "bad interval or timeout: $line" ;; esac
    done < items
    COUNT=$(wc -l < items | tr -d ' ')
    [ "$COUNT" -gt 0 ] || die "the recipe has nothing to run"
}

# What a log gained since it was last read, whole lines only. The first
# read only marks the end: what was there before is not news.
follow() { # ID PATH
    # shellcheck disable=SC2012 # the inode of one named file
    ino=$(ls -i "$2" 2>/dev/null | awk '{ print $1 }')
    [ -r "$2" ] && [ -n "$ino" ] || return 127
    len=$(wc -c < "$2" | tr -d ' ')
    mark="mark.$1"
    if [ ! -f "$mark" ]; then echo "$ino $len" > "$mark"; return 0; fi
    read -r was at < "$mark"
    # Rotated or cut short: read from its start.
    { [ "$was" = "$ino" ] && [ "$at" -le "$len" ]; } || at=0
    skip=0
    [ $((len - at)) -gt "$LIMIT" ] && { at=$((len - LIMIT)); skip=1; }
    tail -c +$((at + 1)) "$2" 2>/dev/null | head -c "$LIMIT" > out.raw
    [ "$(tail -c 1 out.raw | wc -l | tr -d ' ')" = 1 ] || { sed '$d' out.raw > out.cut; mv out.cut out.raw; }
    echo "$ino $((at + $(wc -c < out.raw)))" > "$mark"
    if [ "$skip" = 1 ]; then sed 1d out.raw > out; else mv out.raw out; fi
    rm -f out.raw
}

# Runs a command and kills it after SECONDS. The watcher takes its sleep
# with it when cancelled, so no process outlives what it watched.
bounded() { # SECONDS COMMAND...
    bt=$1; shift
    rm -f timed_out
    ( exec "$@" ) &
    bp=$!
    (
        trap 'kill "$bs" 2>/dev/null; exit 0' TERM
        sleep "$bt" & bs=$!
        wait "$bs" && kill -0 "$bp" 2>/dev/null && : > timed_out && kill "$bp" 2>/dev/null
    ) &
    bw=$!
    wait "$bp"; brc=$?
    kill "$bw" 2>/dev/null
    [ -f timed_out ] && brc=124
    return "$brc"
}

# Runs one item and appends its section to body.
run_item() { # ID EVERY TIMEOUT KIND ARG...
    id=$1 to=$3 kind=$4; shift 4
    start=$(date +%s); rc=0
    : > out
    case $kind in
        read) if [ -r "$1" ]; then head -c "$LIMIT" "$1" > out 2>/dev/null; rc=$?; else rc=127; fi ;;
        follow) follow "$id" "$1"; rc=$? ;;
        run)
            if command -v "$1" >/dev/null; then
                bounded "$to" "$@" > out 2>/dev/null; rc=$?
                head -c "$LIMIT" out > out.cut && mv out.cut out
            else rc=127; fi ;;
    esac
    {
        printf 'section %s %s %s %s %s\n' "$id" "$start" $(( ($(date +%s) - start) * 1000 )) "$rc" "$(wc -c < out | tr -d ' ')"
        cat out
        printf '\n'
    } >> body
}

# Base64 of printable ASCII, in awk: firmware often has no base64 tool.
b64() {
    awk 'BEGIN {
        s = ENVIRON["B64"]
        t = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        for (i = 32; i < 127; i++) ord[sprintf("%c", i)] = i
        n = length(s)
        for (i = 1; i <= n; i += 3) {
            v = ord[substr(s, i, 1)] * 65536 + ord[substr(s, i + 1, 1)] * 256 + ord[substr(s, i + 2, 1)]
            o = o substr(t, int(v / 262144) % 64 + 1, 1) substr(t, int(v / 4096) % 64 + 1, 1)
            o = o (i + 1 <= n ? substr(t, int(v / 64) % 64 + 1, 1) : "=")
            o = o (i + 2 <= n ? substr(t, v % 64 + 1, 1) : "=")
        }
        print o
    }'
}
# Sent with every request: uclient-fetch does not answer a challenge to a
# POST, and busybox wget takes credentials only in the URL.
AUTH="Authorization: Basic $(B64="$DEVICE:$(conf credential)" b64)"

post() { # FILE
    if command -v curl >/dev/null; then
        # From standard input, so the credential is not in the process list.
        printf 'header = "%s"\n' "$AUTH" |
            curl -fsS -m 30 -o /dev/null -K - --data-binary "@$1" "$REPORT"
    elif command -v uclient-fetch >/dev/null; then
        bounded 60 uclient-fetch -q -T 30 -O /dev/null --header="$AUTH" --post-file="$1" "$REPORT"
    else
        bounded 60 wget -q -T 30 -O /dev/null --header="$AUTH" --post-file="$1" "$REPORT"
    fi
}

# Sends the window. One that could not be sent is kept for the next, and
# only one: memory on a gateway is not a queue.
send() { # FROM TO
    {
        echo "cpecontainers-report 1"
        echo "app reflex $VERSION script"
        echo "recipe $RNAME $RSUM"
        echo "device $DEVICE"
        echo "model $(conf model)"
        echo "firmware $(conf firmware)"
        echo "time $1 $2"
        # Everything it collects, due or not, so what went is known.
        echo "items$(awk '{ printf " %s", $1 }' items)"
        cat body
    } > report.new
    rm -f body
    # busybox wget sends a file only up to its first NUL byte, so a report
    # is compressed only for a client that sends it whole.
    if command -v gzip >/dev/null && { command -v curl || command -v uclient-fetch; } >/dev/null; then
        gzip -c report.new > report.gz && mv report.gz report.new
    fi
    if [ -f pending ]; then
        post pending || { log "report not sent; keeping the newest"; mv report.new pending; return; }
        rm -f pending
    fi
    post report.new && { rm -f report.new; return; }
    log "report not sent; keeping it"
    mv report.new pending
}

pause() { sleep "$1" & wait $!; }
trap 'kill $! 2>/dev/null; exit 0' TERM INT

# The first report goes at once, so an install is confirmed. Those after it
# keep to a moment of this gateway's own, so a fleet does not arrive at once.
offset=$(awk -v n="$WINDOW" 'BEGIN { srand(); print int(rand() * n) }')
rm -f mark.*
round=0
from=$(($(date +%s) - 1))
while :; do
    discover
    : > body
    while read -r line; do
        set -f; set -- $line; set +f
        # Every so many windows, and never more than once in one.
        [ $((round % (($2 + WINDOW - 1) / WINDOW))) = 0 ] && run_item "$@" < /dev/null
    done < items
    to=$(date +%s)
    send "$from" "$to"; from=$to
    if [ "$round" = 0 ]; then pause $((offset > 0 ? offset : WINDOW))
    else
        left=$((next - $(date +%s)))
        [ "$left" -gt 0 ] && pause "$left"
    fi
    next=$(($(date +%s) + WINDOW))
    round=$((round + 1))
done
