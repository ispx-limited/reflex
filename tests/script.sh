#!/bin/sh
# Runs the agent and the script on the same made-up gateway and fails
# unless a collector is told the same things by both.
#
#   tests/script.sh <x86_64 musl reflex with receiver and pack-broadcom-wl>
#
# Needs docker and python3. The gateway is busybox, as most are, with
# stand-ins for the chipset's tools that print the packs' own samples.
set -eu
bin=${1:?x86_64 musl reflex binary}
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
name=reflex-script-$$
trap 'docker rm -f "$name" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT

mkdir "$work/bin" "$work/samples"
install -m 0755 "$bin" "$work/bin/reflex"
cp "$root"/packs/broadcom-wl/samples/*.txt "$work/samples/"
cp "$root/script/reflex.sh" "$work/"
cp -R "$root/packs" "$work/packs"
# A container has no wl0 to find.
sed -i -e 's|^each RADIO match .*|each RADIO list wl0 wl1|' \
    -e 's|^each BSS match .*|each BSS list wl0 wl1|' "$work/packs/broadcom-wl/pack.recipe"
"$root/script/recipe.sh" "$work/packs/linux" "$work/packs/broadcom-wl" >"$work/recipe"

cat >"$work/bin/wl" <<'WL'
#!/bin/sh
# wl -i IFACE COMMAND
case $3 in
sta_info) cat /t/samples/sta.txt ;;
bs_data) f=airtime ;; chanim_stats) f=chanim ;; dfs_status_all) f=dfs ;;
phy_tempsense) f=tempsense ;; wpa_auth) f=auth ;; chan_info) f=chaninfo ;;
*) f=$3 ;;
esac
[ -z "${f:-}" ] || cat "/t/samples/$f.txt"
WL
cat >"$work/bin/acs_cli2" <<'ACS'
#!/bin/sh
case "$*" in
*scanresults) cat /t/samples/scan.txt ;;
*"dump chanim") cat /t/samples/acschanim.txt ;;
*) cat /t/samples/acs.txt ;;
esac
ACS
chmod 0755 "$work/bin/wl" "$work/bin/acs_cli2"

cat >"$work/agent.json" <<'J'
{ "Target": [], "Collector": { "Enable": true, "URL": "http://SN1:secret@127.0.0.1:9000/agent" },
  "Bootstrap": { "SerialNumber": "SN1", "Pack": "/t/packs/linux,/t/packs/broadcom-wl" } }
J
cat >"$work/script.conf" <<'C'
report http://127.0.0.1:8081/
credential secret
device SN1
recipe /t/recipe
window 10
C
cat >"$work/collector.py" <<'P'
import base64, http.server, json, sys, time
seen, fail, path = {}, 1, "/out/seen.json"
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(s):
        global fail
        body = json.loads(s.rfile.read(int(s.headers["Content-Length"])))
        ok = s.headers["Authorization"] == "Basic " + base64.b64encode(b"SN1:secret").decode()
        # The first of the script's reports is turned away, to be sent again.
        if s.path == "/script" and fail:
            fail, ok = 0, False
        s.send_response(204 if ok else 401); s.end_headers()
        if ok:
            seen.setdefault(s.path, []).extend(body["Report"])
            json.dump(seen, open(path + ".new", "w")); import os; os.replace(path + ".new", path)
    def log_message(s, *a): pass
http.server.HTTPServer(("127.0.0.1", 9000), H).serve_forever()
P
mkdir "$work/out"; chmod 0777 "$work/out"
docker run -d --name "$name" -v "$work:/t:ro" -v "$work/out:/out" python:3.12-alpine sh -c '
    cp /t/bin/* /usr/bin/
    python3 /t/collector.py &
    reflex receive --listen 127.0.0.1:8081 --collector http://127.0.0.1:9000/script --pack /t/packs/linux,/t/packs/broadcom-wl &
    sleep 1
    reflex --config /t/agent.json --once >/dev/null
    exec sh /t/reflex.sh /t/script.conf' >/dev/null

i=0
until [ "$(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1])).get("/script", [])))' "$work/out/seen.json" 2>/dev/null || echo 0)" -ge 2 ]; do
    i=$((i + 1))
    [ "$i" -lt 50 ] || { echo "FAILED: the script's reports did not arrive"; docker logs "$name" 2>&1 | tail -20; exit 1; }
    sleep 1
done
docker logs "$name" 2>&1 | grep 'reflex:' || true
python3 - "$work/out/seen.json" <<'P'
import json, sys
seen = json.load(open(sys.argv[1]))
R = "Device.X_ISPX-CO_Reflex."
def packs(r):
    return {k[len(R):]: v for k, v in r.items()
            if k.startswith(tuple(R + p for p in ("WiFi.", "WiFi", "System.", "Interface", "Bridge.")))}
agent, script = packs(seen["/agent"][-1]), packs(seen["/script"][0])
# Counters and clocks move between the two; which values there are must not.
missing, extra = sorted(agent.keys() - script.keys()), sorted(script.keys() - agent.keys())
differ = sorted(k for k in agent.keys() & script.keys() if k.startswith("WiFi") and agent[k] != script[k])
for what, ks in (("only the agent reports", missing), ("only the script reports", extra), ("differ", differ)):
    if ks:
        print(f"FAILED: {what}: {ks[:10]}")
if missing or extra or differ:
    sys.exit(1)
status = {r[R + "Pack.Status"] for r in seen["/script"]}
print(f"the same {len(agent)} values from both, {sum(k.startswith('WiFi') for k in agent)} of them Wi-Fi; pack status {status}")
P
