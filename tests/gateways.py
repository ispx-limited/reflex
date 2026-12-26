#!/usr/bin/env python3
"""Runs reflex on emulated gateways and says what it did on each.

  tests/gateways.py BINARIES [prplos] [openwrt] [rdkb]
  tests/gateways.py --check      has the code here been through all of it?

BINARIES is a folder with reflex-x86_64-unknown-linux-musl,
reflex-aarch64-unknown-linux-musl and reflex-receiver-x86_64-unknown-linux-musl:
a release's, or `docker build --target binaries -o out .` and
`--target receiver-binaries`. With no gateway named it runs all three.

Every check in CHECKS ends as a pass, a fail, or a refusal the test saw the
gateway make and that ALLOWED names. Anything else, a check that did not run included, is a
failure: there is no "not tried". Takes about fifteen minutes, needs docker,
/dev/kvm and the harness images of https://github.com/ispx-limited/cpe-labs
(prplos-harness, openwrt-harness, rdkb-harness; PRPLOS_IMAGE and so on name
others). Everything it starts is its own, and is removed.

A full run without a failure writes tests/gateways.md, with a hash of the code
it ran. A release is refused while that is not the code being released.
"""
import concurrent.futures, glob, hashlib, json, os, re, shutil, subprocess, sys, tempfile, time, uuid

R = "Device.X_ISPX-CO_Reflex."
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CHECKS = ["install", "settings", "line", "pings", "usp", "restart", "remove", "script", "script stops"]
CTL = {"prplos": "prplctl", "openwrt": "owrtctl", "rdkb": "rdkctl"}
# What a gateway is known to refuse an app, and why. Not a place for ours.
ALLOWED = {
    ("prplos", "pings"): "an unprivileged container may not",
    ("rdkb", "restart"): "it starts no app after a restart; reflex runs again when its ACS starts it",
}
COLLECTOR = '''
import http.server, json, socket
me = socket.gethostbyname(socket.gethostname())
S = json.dumps({"WindowSeconds": 60, "Target": [
 {"Alias": "tcp", "Type": "TCP", "Host": me, "Port": 80}, {"Alias": "http", "Type": "HTTP", "URL": "http://%s/x" % me},
 {"Alias": "ping", "Type": "ICMP", "Host": me}, {"Alias": "dns", "Type": "DNS", "QueryName": "example.com"}]}).encode()
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        b = self.rfile.read(int(self.headers["Content-Length"]))
        for r in json.loads(b)["Report"]: print(json.dumps([self.path, r]), flush=True)
        self.send_response(204); self.end_headers()
    def do_GET(self):
        self.send_response(200); self.send_header("Content-Length", str(len(S))); self.end_headers(); self.wfile.write(S)
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("0.0.0.0", 80), H).serve_forever()
'''


class Failed(Exception):
    pass


class Refused(Failed):
    """The gateway would not, and the test saw that it was the gateway."""


def sh(*command, timeout=180, check=True):
    try:
        p = subprocess.run(command, capture_output=True, text=True, errors="replace", timeout=timeout)
    except subprocess.TimeoutExpired:
        raise Failed(f"{' '.join(command[:4])} took over {timeout}s") from None
    if check and p.returncode:
        raise Failed(f"{' '.join(command[:4])}: {(p.stderr or p.stdout).strip()[-600:]}")
    return p.stdout + ("" if check else p.stderr)


class Gateway:
    def __init__(self, kind, bins, work):
        self.kind, self.bins, self.work = kind, bins, work
        self.image = os.environ.get(kind.upper() + "_IMAGE") or self.newest()
        self.id = f"reflex-{kind}-{os.getpid()}"
        self.result = {}

    def newest(self):
        tags = sh("docker", "images", f"{self.kind}-harness", "--format", "{{.Repository}}:{{.Tag}}").split()
        if not tags:
            raise SystemExit(f"no {self.kind}-harness image: build it from cpe-labs")
        return tags[0]

    def name(self, what):
        return f"{self.id}-{what}"

    def say(self, text):
        print(f"[{self.kind}] {text}", flush=True)

    def start(self, what, *args, image="python:3-alpine", command=()):
        sh("docker", "run", "-d", "--name", self.name(what), "--network", self.id, *args, image, *command)
        return sh("docker", "inspect", self.name(what), "--format", "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}").strip()

    def run(self, command, timeout=60):
        out = sh("docker", "exec", self.name("gw"), CTL[self.kind], "run", command, str(timeout), timeout=timeout + 45, check=False)
        return out.replace("\r", "")

    def until(self, what, seconds, ready):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            try:
                if ready():
                    return
            except Failed:
                pass  # the console does not answer while it boots
            time.sleep(3)
        raise Failed(f"no {what} in {seconds}s")

    def reports(self, path="/agent"):
        lines = sh("docker", "logs", self.name("collector")).splitlines()
        return [r for p, r in (json.loads(l) for l in lines if l.startswith("[")) if p == path]

    def more(self, n, seconds, path="/agent"):
        had = len(self.reports(path))
        self.until(f"{n} more reports", seconds, lambda: len(self.reports(path)) >= had + n)
        return self.reports(path)[-1]

    def check(self, name, do):
        try:
            self.result[name] = ("pass", do() or "")
        except Refused as e:
            self.result[name] = ("refused", str(e))
        except Exception as e:
            self.result[name] = ("fail", str(e))
        self.say(f"{name}: {': '.join(x for x in self.result[name] if x)}")
        return self.result[name][0] == "pass"

    def boot(self):
        sh("docker", "network", "create", self.id)
        self.collector = self.start("collector", command=("python", "-c", COLLECTOR))
        files = os.path.join(self.work, "files")
        os.mkdir(files)
        self.settings = {"REFLEX_COLLECTOR_URL": f"http://{self.collector}/agent", "REFLEX_SERIAL_NUMBER": "GWTEST1"}
        self.package(files)
        self.receiver = self.start("receiver", image=self.build("receiver", "reflex-receiver-x86_64-unknown-linux-musl", ["receive"]),
                                   command=("--collector", f"http://{self.collector}/script"))
        shutil.copy(f"{ROOT}/script/reflex.sh", files)
        with open(f"{files}/recipe", "w") as f:
            f.write(sh(f"{ROOT}/script/recipe.sh", f"{ROOT}/packs/linux"))
        with open(f"{files}/conf", "w") as f:
            f.write(f"report http://{self.receiver}:8081/\ncredential secret\ndevice GWTEST1\n"
                    "recipe /tmp/reflex/recipe\nstate /tmp/reflex/state\nwindow 30\n")
        # Copied in, not mounted: a file put there later is seen too.
        sh("docker", "create", "--name", self.name("files"), "--network", self.id, "--network-alias", "files.lab",
           "python:3-alpine", "python", "-m", "http.server", "8080", "-d", "/srv")
        sh("docker", "cp", files + "/.", self.name("files") + ":/srv")
        sh("docker", "start", self.name("files"))
        self.files = sh("docker", "inspect", self.name("files"), "--format", "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}").strip()
        # The OpenWrt harness opens the Broker's sockets only once it has
        # reached a Controller's MQTT broker, so it is given one.
        if self.kind == "openwrt":
            mqtt = self.start("mqtt", image="eclipse-mosquitto:2", command=(
                "sh", "-c", "printf 'listener 1883\\nallow_anonymous true\\n' > /tmp/m; exec mosquitto -c /tmp/m"))
        args = {"prplos": ["--device", "/dev/kvm", "-e", "REGISTRY_INSECURE=1"],
                "openwrt": ["--device", "/dev/kvm", "-e", "REGISTRY_INSECURE=1", "-e", f"USP_BROKER={mqtt}"] if self.kind == "openwrt" else [], "rdkb": []}[self.kind]
        self.start("gw", *args, image=self.image)
        ready = f"{self.kind}-harness: ready"
        self.until("boot", 1200, lambda: ready in sh("docker", "logs", self.name("gw"), check=False))
        self.say(f"up ({self.image})")
        # prplOS sometimes has no execution environment until a reboot.
        up = {"prplos": ("ubus-cli 'SoftwareModules.ExecEnv.1.Status?'", '"Up"'),
              "openwrt": ("obuspa -c get Device.SoftwareModules.ExecEnv.1.Status", "=> Up")}.get(self.kind)
        if up:
            try:
                self.until("execution environment", 90, lambda: up[1] in self.run(up[0], 20))
            except Failed:
                self.reboot()
                self.until("execution environment", 240, lambda: up[1] in self.run(up[0], 20))
        if self.kind == "prplos":
            self.until("name lookup", 400, lambda: re.search(r"registry\.lab\s+Address: \d", self.run("nslookup registry.lab 2>&1", 20)))

    def build(self, what, binary, entry=(), config=None):
        d = tempfile.mkdtemp(dir=self.work)
        shutil.copy(f"{self.bins}/{binary}", f"{d}/reflex")
        os.chmod(f"{d}/reflex", 0o755)
        shutil.copy(config or f"{ROOT}/config.image.json", f"{d}/config.json")
        with open(f"{d}/Dockerfile", "w") as f:
            f.write("FROM scratch\nCOPY reflex /usr/bin/reflex\nCOPY config.json /etc/reflex/config.json\n"
                    f"ENTRYPOINT {json.dumps(['/usr/bin/reflex', *entry])}\n")
        sh("docker", "build", "-q", "--provenance=false", "--platform", "linux/amd64", "-t", f"{self.id}-{what}", d)
        return f"{self.id}-{what}"

    def package(self, files):
        """What this gateway installs: an image in a registry, or for RDK-B a
        tar of a bundle, with its settings inside."""
        if self.kind == "rdkb":
            b = f"{self.work}/bundle"
            for d in ("usr/bin", "etc/reflex", "dev", "proc", "tmp", "var/run/usp"):
                os.makedirs(f"{b}/rootfs/{d}")
            open(f"{b}/rootfs/etc/resolv.conf", "w").close()
            shutil.copy(f"{self.bins}/reflex-aarch64-unknown-linux-musl", f"{b}/rootfs/usr/bin/reflex")
            os.chmod(f"{b}/rootfs/usr/bin/reflex", 0o755)
            shutil.copy(f"{ROOT}/config.image.json", f"{b}/rootfs/etc/reflex/config.json")
            caps = ["CAP_AUDIT_WRITE", "CAP_KILL"]
            bind = lambda path, *o: {"destination": path, "type": "bind", "source": path, "options": list(o)}
            tmpfs = lambda path: {"destination": path, "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "noexec"]}
            with open(f"{b}/config.json", "w") as f:
                json.dump({
                    "ociVersion": "1.0.2-dobby", "platform": {"os": "linux", "arch": "arm64"},
                    "process": {"terminal": False, "user": {"uid": 0, "gid": 0, "additionalGids": []}, "args": ["/usr/bin/reflex"],
                                "cwd": "/", "env": ["PATH=/usr/bin"] + [f"{k}={v}" for k, v in self.settings.items()],
                                "capabilities": {k: caps for k in ("bounding", "effective", "inheritable", "permitted", "ambient")},
                                "rlimits": [{"type": "RLIMIT_NOFILE", "hard": 1024, "soft": 1024}], "noNewPrivileges": True},
                    "root": {"path": "rootfs", "readonly": False}, "hostname": "reflex",
                    "mounts": [tmpfs("/tmp"), tmpfs("/dev"), bind("/etc/resolv.conf", "bind", "ro"),
                               bind("/var/run/usp", "rbind", "nosuid", "nodev"),
                               {"destination": "/proc", "type": "proc", "source": "proc", "options": ["nosuid", "noexec", "nodev"]}],
                    "linux": {"devices": [], "resources": {"devices": [{"allow": False, "access": "rwm"}],
                                                           "memory": {"limit": 16777216, "swap": 16777216}},
                              "namespaces": [{"type": t} for t in ("pid", "ipc", "uts", "mount")]},
                    "rdkPlugins": {}}, f)
            sh("tar", "--owner=0", "--group=0", "--numeric-owner", "-C", b, "-cf", f"{files}/reflex.tar", "config.json", "rootfs")
            return
        self.image_built = self.build("agent", "reflex-x86_64-unknown-linux-musl")
        certs = f"{self.work}/certs"
        os.mkdir(certs)
        sh("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=registry.lab",
           "-addext", "subjectAltName=DNS:registry.lab", "-keyout", f"{certs}/key.pem", "-out", f"{certs}/cert.pem")
        sh("docker", "create", "--name", self.name("registry"), "--network", self.id, "--network-alias", "registry.lab", "-p", "127.0.0.1::443",
           "-e", "REGISTRY_HTTP_ADDR=0.0.0.0:443", "-e", "REGISTRY_HTTP_TLS_CERTIFICATE=/certs/cert.pem",
           "-e", "REGISTRY_HTTP_TLS_KEY=/certs/key.pem", "registry:2.8.3")
        sh("docker", "cp", certs, self.name("registry") + ":/certs")
        sh("docker", "start", self.name("registry"))
        port = sh("docker", "port", self.name("registry"), "443").split(":")[-1].strip()
        self.pushed = f"127.0.0.1:{port}/reflex:test"
        sh("docker", "tag", self.image_built, self.pushed)
        self.until("push", 60, lambda: sh("docker", "push", "-q", self.pushed))

    def reboot(self):
        self.run("(sleep 3; reboot) >/dev/null 2>&1 &", 20)
        time.sleep(60 if self.kind == "rdkb" else 40)
        sh("docker", "exec", self.name("gw"), CTL[self.kind], "wait", "900", timeout=960, check=False)

    def install(self):
        unit, env = uuid.uuid5(uuid.NAMESPACE_DNS, "reflex.example"), self.settings.items()
        if self.kind == "prplos":
            said = self.run("ubus-cli \"SoftwareModules.InstallDU(URL='docker://registry.lab/reflex:test', "
                            f"UUID='{unit}', ExecutionEnvRef='generic', "
                            "HostObject=[{Source='/var/run/usp',Destination='/run/usp',Options='type=mount,bind,create=dir'}], "
                            "NetworkConfig={AccessInterfaces=[{Reference='Lan'},{Reference='Wan'}]}, EnvVariable=["
                            + ",".join("{Key='%s',Value='%s'}" % kv for kv in env) + "])\"", 120)
        elif self.kind == "openwrt":
            said = self.run(f"obuspa -c operate 'Device.SoftwareModules.InstallDU(URL=docker://registry.lab/reflex:test,UUID={unit},"
                            "ExecutionEnvRef=Device.SoftwareModules.ExecEnv.1"
                            + "".join(f",EnvVariable.{i}.Key={k},EnvVariable.{i}.Value={v}" for i, (k, v) in enumerate(env, 1)) + ")'", 120)
        else:
            said = self.run("obuspa -c operate 'Device.SoftwareModules.InstallDU(URL=http://files.lab:8080/reflex.tar,"
                            f"UUID={unit},ExecutionEnvRef=default)'", 120)
        try:
            self.more(1, 240)
        except Failed as e:
            raise Failed(f"{e}. The install said: {said[-400:]} {self.run('logread 2>/dev/null | grep -i reflex | tail -5', 30)[-600:]}") from None

    def answered(self, *targets):
        r = self.reports()[-1]
        for i in range(1, 6):
            name = r.get(f"{R}Target.{i}.Alias")
            if name in targets:
                sent, lost = r.get(f"{R}Target.{i}.Result.Sent"), r.get(f"{R}Target.{i}.Result.Lost")
                if r.get(f"{R}Target.{i}.Status") == "Error_NotPermitted":
                    raise Refused(f"{name} is not permitted")
                if not sent or lost:
                    raise Failed(f"{name}: {r.get(f'{R}Target.{i}.Status')}, {sent} sent, {lost} lost")
                targets = [t for t in targets if t != name]
        if targets:
            raise Failed(f"no {' or '.join(targets)} target")

    def settled(self):
        r = self.more(2, 260)
        got = r.get(R + "Identity.SerialNumber"), r.get(R + "WindowSeconds"), r.get(R + "Pack.Status")
        if got != ("GWTEST1", 60, "Collecting"):
            raise Failed(f"serial, window and pack status are {got}; failed: {r.get(R + 'Pack.FailedItems')}")

    def usp(self):
        said = self.run(f"obuspa -c get {R}Target.1.Alias", 60)
        if "=> tcp" not in said:
            raise Failed(said.strip()[-200:])

    def restart(self):
        time.sleep(60)  # prplOS forgets an app rebooted just after its install
        had, at = len(self.reports()), time.monotonic()
        self.reboot()
        if self.kind == "rdkb" and "Idle" in self.run("sleep 60; obuspa -c get Device.SoftwareModules.ExecutionUnit.1.Status", 90):
            self.run("obuspa -c operate 'Device.SoftwareModules.ExecutionUnit.1.SetRequestedState(RequestedState=Active)'", 90)
            self.more(3, 300)
            self.answered("tcp", "http")
            raise Refused("reporting again once told to start")
        self.until("reports after a restart", 600, lambda: len(self.reports()) >= had + 3)
        self.answered("tcp", "http")
        return f"reporting again within {int(time.monotonic() - at)}s"

    def remove_app(self):
        if self.kind == "prplos":
            self.run("ubus-cli 'SoftwareModules.DeploymentUnit.1.Uninstall()'", 90)
        else:
            self.run("obuspa -c operate 'Device.SoftwareModules.DeploymentUnit.1.Uninstall()'", 90)
        time.sleep(45)
        had = len(self.reports())
        time.sleep(75)
        if len(self.reports()) != had:
            raise Failed("it is still reporting")

    def script(self):
        self.run("rm -rf /tmp/reflex; mkdir -p /tmp/reflex; cd /tmp/reflex; for f in reflex.sh recipe conf; do "
                 f"wget -q -O $f http://{self.files}:8080/$f || curl -s -o $f http://{self.files}:8080/$f; done; "
                 "(sh reflex.sh /tmp/reflex/conf > log 2>&1 &); sleep 1", 60)
        try:
            self.until("reports from the script", 200, lambda: len(self.reports("/script")) >= 3)
        except Failed as e:
            raise Failed(f"{e}: {self.run('cat /tmp/reflex/log', 20)[-400:]}") from None
        times = [r["CollectionTime"] for r in self.reports("/script")]
        if len(set(times)) != len(times):
            raise Failed("the same report arrived twice")
        said = self.run("cat /tmp/reflex/log", 20)
        if "not sent" in said:
            raise Failed(said.strip()[-300:])
        r = self.reports("/script")[0]
        if r.get(R + "Pack.Status") != "Collecting":
            raise Failed(f"could not read {r.get(R + 'Pack.FailedItems')}")

    def script_stops(self):
        self.run("kill $(ps w 2>/dev/null | grep '[r]eflex.sh' | awk '{print $1}')", 20)
        time.sleep(15)
        had = len(self.reports("/script"))
        time.sleep(50)
        if len(self.reports("/script")) != had or "[r]" in self.run("ps w | grep 'reflex.s[h]' || echo none", 20).replace("none", ""):
            raise Failed("it is still reporting")

    def test(self):
        self.boot()
        if self.check("install", self.install):
            self.check("settings", self.settled)
            self.check("line", lambda: self.answered("tcp", "http", "dns"))
            self.check("pings", lambda: self.answered("ping"))
            self.check("usp", self.usp)
            self.check("restart", self.restart)
            self.check("remove", self.remove_app)
        if self.check("script", self.script):
            self.check("script stops", self.script_stops)

    def clean(self):
        for what in ("gw", "collector", "receiver", "files", "registry", "mqtt"):
            sh("docker", "rm", "-f", "-v", self.name(what), check=False)
        sh("docker", "network", "rm", self.id, check=False)
        for image in (f"{self.id}-agent", f"{self.id}-receiver", getattr(self, "pushed", None)):
            if image:
                sh("docker", "rmi", image, check=False)


def test(kind, bins):
    with tempfile.TemporaryDirectory() as work:
        g = Gateway(kind, bins, work)
        try:
            g.test()
        except Exception as e:
            g.say(f"stopped: {e}")
        finally:
            g.clean()
        return kind, g.result


def code():
    """A hash of what runs on a gateway, release numbers aside."""
    h = hashlib.sha256()
    for path in sorted(p for d in ("src", "packs", "script") for p in glob.glob(f"{ROOT}/{d}/**", recursive=True)
                       if os.path.isfile(p) and "/samples/" not in p) + [f"{ROOT}/config.image.json"]:
        with open(path, "rb") as f:
            text = re.sub(rb"(?m)^VERSION=.*$", b"", f.read())
        h.update(os.path.relpath(path, ROOT).encode() + b"\0" + text + b"\0")
    return h.hexdigest()


def record(table):
    with open(f"{ROOT}/tests/gateways.md", "w") as f:
        f.write("# What reflex did on each gateway\n\nWritten by `tests/gateways.py`, not by hand.\n\n"
                f"{table}\n\nRun {time.strftime('%Y-%m-%d')}, code {code()}\n")


def checked():
    try:
        with open(f"{ROOT}/tests/gateways.md") as f:
            ran = re.search(r"code (\w+)", f.read())[1]
    except (OSError, TypeError):
        ran = None
    if ran != code():
        sys.exit("this code has not been through tests/gateways.py on every gateway: run it, and commit tests/gateways.md")
    print("tests/gateways.md is for this code")


def main():
    if sys.argv[1:] == ["--check"]:
        return checked()
    if len(sys.argv) < 2 or not os.path.isdir(sys.argv[1]) or not set(sys.argv[2:]) <= set(CTL):
        sys.exit(__doc__)
    kinds = sys.argv[2:] or list(CTL)
    with concurrent.futures.ThreadPoolExecutor() as pool:
        results = dict(pool.map(lambda k: test(k, os.path.abspath(sys.argv[1])), kinds))
    bad = 0
    table = ["| Check | " + " | ".join(kinds) + " |", "|---|" + "---|" * len(kinds)]
    for check in CHECKS:
        row = []
        for kind in kinds:
            got = results[kind].get(check, ("did not run", ""))[0]
            if got == "refused" and (kind, check) in ALLOWED:
                got = "not on this gateway: " + ALLOWED[kind, check]
            elif got != "pass":
                bad += 1
            row.append(got)
        table.append(f"| {check} | " + " | ".join(row) + " |")
    table = "\n".join(table)
    print("\n" + table)
    if bad:
        sys.exit(f"\n{bad} without a pass")
    if set(kinds) == set(CTL):
        record(table)


if __name__ == "__main__":
    main()
