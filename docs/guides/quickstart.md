# Quickstart

See what reflex reports from your own machine, with Docker and no gateway.
Replace `<version>` with one from the
[releases](https://github.com/ispx-limited/reflex/releases).

## One report

```bash
docker run --rm ghcr.io/ispx-limited/reflex:<version> --once
```

It probes once, prints a report and exits. The report is one line of JSON,
each value under its full data model path:

```text
"Device.X_ISPX-CO_Reflex.Target.1.Alias":"resolver"
"Device.X_ISPX-CO_Reflex.Target.1.Result.AverageRTT":1203
"Device.X_ISPX-CO_Reflex.Vantage.IPv4AddressScope":"Private"
```

Round trips are in microseconds.

## Send it somewhere

Any server that takes a POST and answers 2xx is a collector. Save this as
`collector.py` and run it with `python3 collector.py`:

```python
import http.server, json

class Collector(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        for report in body["Report"]:
            print(report["CollectionTime"], len(report), "values")
        self.send_response(204)
        self.end_headers()

http.server.HTTPServer(("", 9080), Collector).serve_forever()
```

Then, in another terminal:

```bash
docker run --rm --network host \
  -e REFLEX_COLLECTOR_URL=http://127.0.0.1:9080/ \
  ghcr.io/ispx-limited/reflex:<version>
```

The collector prints a line within a second: reflex reports once as it
starts, so an install is confirmed at once. The next comes when the first
window closes, five minutes later, and stopping it with Ctrl C sends the
window it was in.

## Next

- [Install it on a gateway](container.md).
- [Choose what it measures](../reference/configuration.md).
- [Tell a fleet what to measure from the collector](collector.md#what-the-collector-tells-the-agent).
