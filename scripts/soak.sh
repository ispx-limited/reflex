#!/bin/sh
# Runs reflex inside a container with a gateway's memory limit and a busy
# home's worth of Wi-Fi clients, and fails if the kernel kills it.
#
#   scripts/soak.sh <x86_64 musl binary> [minutes] [clients] [memory]
#
# The limit is the container's, as on a gateway: the agent, the chipset
# tool it runs and the file cache all count against it. The collector is
# off, so every window stays in the history: the worst case, a collector
# outage. A build with no bound on its history passed every test and was
# killed on a gateway after 2.5 hours with eleven clients, at 8000 kB; with the default hundred
# clients a window is large enough that the history reaches its budget
# within about eight minutes, so a run of twelve sees the plateau. The
# run fails on an out-of-memory kill, and on memory still growing at the
# end.
#
# The chipset is a stand-in: a `wl` that prints the broadcom-wl pack's own
# samples, with as many clients as asked for. Needs docker.
set -eu

bin=${1:?x86_64 musl reflex binary}
minutes=${2:-12}
clients=${3:-100}
memory=${4:-8000k}
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
name=reflex-soak-$$
trap 'docker rm -f "$name" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT

samples=$root/packs/broadcom-wl/samples
mkdir -p "$work/bin" "$work/samples" "$work/pack"
install -m 0755 "$bin" "$work/bin/reflex"
cp "$samples"/*.txt "$work/samples/"

# One client's block from the sample, repeated with a MAC of its own, half
# on each radio: the pack keeps 128 KB of one command's output, about
# fifty clients, so a radio's share stays under that.
awk '/^\[VER 8\] STA /{n++} n==1' "$samples/sta.txt" >"$work/one-sta.txt"
i=0
for radio in wl0 wl1; do
  : >"$work/samples/sta-$radio.txt"
  n=0
  while [ "$n" -lt $((clients / 2)) ]; do
    mac=$(printf '02:00:00:00:%02x:%02x' $((i / 256)) $((i % 256)))
    sed "1s/STA [0-9a-f:]*:/STA $mac:/" "$work/one-sta.txt" >>"$work/samples/sta-$radio.txt"
    i=$((i + 1))
    n=$((n + 1))
  done
done

cat >"$work/bin/wl" <<'WL'
#!/bin/sh
# wl -i IFACE COMMAND [ARGS]
radio=$2
shift 2
case "$1" in
sta_info) cat "/soak/samples/sta-$radio.txt" ;;
map) cat /soak/samples/map.txt ;;
ssid) cat /soak/samples/ssid.txt ;;
bs_data) cat /soak/samples/airtime.txt ;;
chanim_stats) cat /soak/samples/chanim.txt ;;
dfs_status_all) cat /soak/samples/dfs.txt ;;
counters) cat /soak/samples/counters.txt ;;
phy_tempsense) cat /soak/samples/tempsense.txt ;;
txchain) cat /soak/samples/txchain.txt ;;
rxchain) cat /soak/samples/rxchain.txt ;;
wpa_auth) cat /soak/samples/auth.txt ;;
bss) cat /soak/samples/bss.txt ;;
chan_info) cat /soak/samples/chaninfo.txt ;;
*) exit 1 ;;
esac
WL
cat >"$work/bin/acs_cli2" <<'ACS'
#!/bin/sh
# acs_cli2 -i RADIO -R | dump WHAT
case "$*" in
*scanresults) cat /soak/samples/scan.txt ;;
*"dump chanim") cat /soak/samples/acschanim.txt ;;
*) cat /soak/samples/acs.txt ;;
esac
ACS
chmod 0755 "$work/bin/wl" "$work/bin/acs_cli2"

# The pack as shipped, with its radios named rather than found: a
# container has no /sys/class/net/wl0.
cp -r "$root/packs/broadcom-wl/." "$work/pack/"
sed -i -e 's|^each RADIO match .*|each RADIO list wl0 wl1|' \
  -e 's|^each BSS match .*|each BSS list wl0 wl1|' "$work/pack/pack.recipe"

cat >"$work/config.json" <<JSON
{
  "WindowSeconds": 60,
  "Target": [{ "Alias": "loopback", "Type": "TCP", "Host": "127.0.0.1", "Port": 9, "Interval": 5 }],
  "Bootstrap": { "Pack": "/soak/pack,/soak/linux" }
}
JSON
cp -r "$root/packs/linux" "$work/linux"

docker run -d --name "$name" --memory "$memory" --memory-swap "$memory" \
  -v "$work:/soak:ro" busybox:stable \
  sh -c 'cp /soak/bin/wl /soak/bin/acs_cli2 /usr/bin/ && exec /soak/bin/reflex --config /soak/config.json' >/dev/null

echo "reflex in a $memory container, $clients clients, $minutes minutes"
peak=0
m=0
while [ "$m" -lt "$minutes" ]; do
  sleep 60
  m=$((m + 1))
  running=$(docker inspect -f '{{.State.Running}}' "$name")
  [ "$running" = true ] || break
  used=$(docker stats --no-stream --format '{{.MemUsage}}' "$name" | cut -d/ -f1 | tr -d ' ')
  rss=$(docker exec "$name" sh -c 'grep VmRSS /proc/1/status' | awk '{print $2}')
  echo "  minute $m: container $used, reflex ${rss} kB resident"
  [ "${rss:-0}" -gt "$peak" ] && peak=$rss
  # The last four readings, oldest first.
  r3=${r2:-}; r2=${r1:-}; r1=${r0:-}; r0=$rss
done

killed=$(docker inspect -f '{{.State.OOMKilled}}' "$name")
running=$(docker inspect -f '{{.State.Running}}' "$name")
if [ "$killed" = true ] || [ "$running" != true ]; then
  echo "FAILED: reflex did not survive (out of memory: $killed)"
  docker logs "$name" 2>&1 | tail -5
  exit 1
fi
# Surviving is not enough: at this size a history with no bound would
# take twice as long to reach the limit as the run lasts. Memory has to
# have levelled off, which is growth of under 300 kB over the last three
# minutes (a bounded history grows about 100 kB there, an unbounded one
# about 700).
if [ -n "${r3:-}" ] && [ $((r0 - r3)) -gt 300 ]; then
  echo "FAILED: memory is still growing: $r3 kB to $r0 kB over the last three minutes"
  exit 1
fi
echo "survived and levelled off: peak ${peak} kB resident in a $memory container"
