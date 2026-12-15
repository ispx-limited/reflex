# reflex data model

Generated from `docs/reflex-1-0-0.xml` by `scripts/dm-doc.py`; edit the
XML, not this file. The XML is a Broadband Forum data model document
(`cwmp-datamodel-1-16`) extending `Device:2.21` (TR-181 issue 2), and
validates with the BBF report tool.

Vendor extension to the Device:2 root data model for reflex, an agent that measures subscriber quality of experience from inside the gateway: latency, loss and jitter to configured targets over ICMP, TCP, UDP (STAMP), DNS and HTTP, on IPv4 and IPv6, summarised per window, kept as history, and raised as events when thresholds are crossed.

The same parameter names serve the objects reflex registers as a USP
Service, the TR-181 Bulk Data JSON it pushes to a collector, and its
configuration file.

## `Device.X_ISPX-CO_Reflex.`

Quality-of-experience measurement from the gateway. Each `Target` is probed on its own interval; results are summarised per window of `WindowSeconds` and the last `HistoryWindows` windows are kept in memory.

| Parameter | Type | Units, values | Access | Default | Description |
|---|---|---|---|---|---|
| `Enable` | boolean | - | W | true | Enables or disables all probing. Disabling keeps configuration and history. |
| `Status` | string | `Disabled`, `Enabled`, `Error_Misconfigured` | R | - | Status of the agent. |
| `Version` | string(32) | - | R | - | Version of the agent. |
| `WindowSeconds` | unsignedInt [60:3600] | seconds | W | 300 | Length of an aggregation window in seconds. Results are published, history recorded and thresholds evaluated once per window. |
| `HistoryWindows` | unsignedInt [1:2016] | - | W | 288 | Number of closed windows kept in memory per `Target`, for a Controller or collector to catch up on after an outage. History is not written to persistent storage. |
| `Resolver` | string(64) | - | W | empty | DNS resolver for host names and for {{enum\|DNS\|Target.{i}.Type}} targets with no {{param\|Target.{i}.Host}}, as an IPv4 or IPv6 address (link-local with an interface scope). empty uses the execution environment's resolver configuration, or the default gateway when it provides none; `Vantage.ResolverSource` says which. |
| `TargetNumberOfEntries` | unsignedInt | - | R | - | Number of entries in the table. |

### `Device.X_ISPX-CO_Reflex.PathTrace()` (asynchronous command)

Traces the path to a host, MTR-style: probes with increasing hop limit, several per hop, reporting each hop's loss and round trip times. The agent SHOULD use UDP probes and read the routers' ICMP errors from the socket error queue, which requires no raw socket. Where neither that nor a raw socket is available the command MUST complete with `Status` `Error_NotPermitted`.

Input:

| Argument | Type | Units, values | Default | Description |
|---|---|---|---|---|
| `Host` | string(256) | - | required | Host name or address to trace to. |
| `ProtocolVersion` | string | `Any`, `IPv4`, `IPv6` | Any | Address family to trace over. |
| `MaxHops` | unsignedInt [1:64] | - | 30 | Highest hop limit probed. |
| `ProbesPerHop` | unsignedInt [1:10] | - | 3 | Probes sent at each hop limit. |
| `Timeout` | unsignedInt [100:10000] | milliseconds | 1000 | Time in milliseconds to wait for each probe's answer. |

Output:

| Argument | Type | Units, values | Default | Description |
|---|---|---|---|---|
| `Status` | string | `Complete`, `Error_CannotResolveHostName`, `Error_NoRouteToHost`, `Error_MaxHopCountExceeded`, `Error_NotPermitted`, `Error_Other` | - | Outcome of the trace. |
| `ResolvedAddress` | IPAddress | - | - | Address traced to. |

Output table `Hop.{i}.`: 

| Field | Type | Units, values | Default | Description |
|---|---|---|---|---|
| `Host` | string(256) | - | - | Name of the hop, if it resolves; otherwise empty. |
| `Address` | IPAddress | - | - | Address that answered at this hop limit; empty if none did. |
| `Sent` | unsignedInt | - | - | Probes sent at this hop limit. |
| `Lost` | unsignedInt | - | - | Probes with no answer. |
| `MinimumRTT` | unsignedInt | microseconds | - | Shortest round trip in microseconds. |
| `AverageRTT` | unsignedInt | microseconds | - | Mean round trip in microseconds. |
| `MaximumRTT` | unsignedInt | microseconds | - | Longest round trip in microseconds. |

### `Device.X_ISPX-CO_Reflex.HTTPTest()` (asynchronous command)

Fetches a URL once and reports the time spent in each phase.

Input:

| Argument | Type | Units, values | Default | Description |
|---|---|---|---|---|
| `URL` | URL | - | required | URL to fetch. HTTP MUST be supported; HTTPS is supported in builds that carry TLS. |
| `ProtocolVersion` | string | `Any`, `IPv4`, `IPv6` | Any | Address family to connect over. |
| `Timeout` | unsignedInt [100:60000] | milliseconds | 10000 | Time in milliseconds before the fetch is abandoned. |

Output:

| Argument | Type | Units, values | Default | Description |
|---|---|---|---|---|
| `Status` | string | `Complete`, `Error_CannotResolveHostName`, `Error_NoRouteToHost`, `Error_Timeout`, `Error_TLS`, `Error_Other` | - | Outcome of the fetch. |
| `StatusCode` | unsignedInt [:999] | - | - | HTTP status code of the response. |
| `DNSTime` | unsignedInt | microseconds | - | Name resolution time in microseconds; 0 for an address. |
| `ConnectTime` | unsignedInt | microseconds | - | TCP connection time in microseconds. |
| `TLSTime` | unsignedInt | microseconds | - | TLS handshake time in microseconds; 0 for HTTP. |
| `TimeToFirstByte` | unsignedInt | microseconds | - | Time in microseconds from sending the request to the first byte of the response. |
| `TotalTime` | unsignedInt | microseconds | - | Time in microseconds from the start of resolution to the last byte of the response. |
| `BytesReceived` | unsignedLong | - | - | Response bytes received, headers included. |

### `Device.X_ISPX-CO_Reflex.ProbeNow()` (asynchronous command)

Probes one target once, outside its interval, without counting the result in the window.

Input:

| Argument | Type | Units, values | Default | Description |
|---|---|---|---|---|
| `Target` | string | - | required | Path of the target to probe. |

Output:

| Argument | Type | Units, values | Default | Description |
|---|---|---|---|---|
| `Status` | string | `Complete`, `Lost`, `Error_CannotResolveHostName`, `Error_NotPermitted`, `Error_Other` | - | Outcome of the probe. `Lost` means no answer within the target's timeout. |
| `RTT` | unsignedInt | microseconds | - | Round trip in microseconds. |

## `Device.X_ISPX-CO_Reflex.Identity.`

Which gateway this is, for a collector that has no ACS to ask. Reported with every window.

| Parameter | Type | Units, values | Access | Default | Description |
|---|---|---|---|---|---|
| `SerialNumber` | string(64) | - | R | - | The gateway's serial number, as whatever installed the agent wrote it into the agent's configuration file; empty when nothing did. Not settable by a Controller. |
| `MACAddress` | MACAddress | - | R | - | MAC address of `#.Vantage.IPv4Interface`. Where the agent shares the gateway's network this is the gateway's WAN MAC address. |

## `Device.X_ISPX-CO_Reflex.Vantage.`

Where the agent measures from, found at start and refreshed every window. Execution environments attach an app on the gateway's WAN, behind its NAT or in a network of their own, and grant different permissions; results are read against this object.

| Parameter | Type | Units, values | Access | Default | Description |
|---|---|---|---|---|---|
| `IPv4Interface` | string(64) | - | R | - | Interface of the IPv4 default route as the agent sees it; empty if there is none. |
| `IPv4Address` | IPAddress | - | R | - | IPv4 address on `IPv4Interface`. |
| `IPv4AddressScope` | string | `Public`, `Private` | R | - | Scope of `IPv4Address`. |
| `IPv4Gateway` | IPAddress | - | R | - | Next hop of the IPv4 default route. |
| `IPv6Interface` | string(64) | - | R | - | Interface of the IPv6 default route; empty if there is none. |
| `IPv6Address` | IPAddress | - | R | - | First global or unique local IPv6 address on `IPv6Interface`. |
| `IPv6AddressScope` | string | `Global`, `ULA` | R | - | Scope of `IPv6Address`. |
| `IPv6Gateway` | IPAddress | - | R | - | Next hop of the IPv6 default route, usually link-local. |
| `Resolver` | IPAddress | - | R | - | DNS resolver in use. |
| `ResolverSource` | string | `Config`, `ResolvConf`, `Local`, `Gateway`, `None` | R | - | Where `Resolver` came from. |
| `ICMPv4Method` | string | `Datagram`, `Raw`, `None` | R | - | How ICMP echo is sent. |
| `ICMPv6Method` | string | `Datagram`, `Raw`, `None` | R | - | How ICMPv6 echo is sent. |
| `PathTraceMethod` | string | `ErrorQueue`, `Raw`, `None` | R | - | How `#.PathTrace()` probes. |
| `USPBroker` | boolean | - | R | - | Whether a USP Broker socket is available to the agent. |

## `Device.X_ISPX-CO_Reflex.Target.{i}.`

A measurement probed every `Interval` and summarised per window. A dual-stack measurement is two rows, one per `ProtocolVersion`.

Table: rows can be added and deleted; counted by `TargetNumberOfEntries`; up to 32 rows; unique key `Alias`.

| Parameter | Type | Units, values | Access | Default | Description |
|---|---|---|---|---|---|
| `Enable` | boolean | - | W | true | Enables or disables this target. |
| `Alias` | Alias | - | W | - | A non-volatile unique key for the row. |
| `Type` | string | `ICMP`, `TCP`, `UDP`, `DNS`, `HTTP` | W | - | What is measured. |
| `Host` | string(256) | - | W | empty | Name or address to probe. An IPv6 link-local address MAY carry an interface scope (fe80::1%br-lan). For `DNS` it is the resolver; empty uses `#.Vantage.Resolver`. Not used for `HTTP`. |
| `Port` | unsignedInt [:65535] | - | W | 0 | Port for `TCP` and `UDP`. For `UDP`, 0 means 862, the STAMP port. |
| `ProtocolVersion` | string | `Any`, `IPv4`, `IPv6` | W | Any | Address family to probe over. `Any` uses the first address the host resolves to. |
| `Interval` | unsignedInt [1:3600] | seconds | W | 5 | Time between probes in seconds. Each target starts at a random offset within its interval so a fleet does not probe in step. |
| `Timeout` | unsignedInt [100:30000] | milliseconds | W | 2000 | Time in milliseconds before a probe counts as lost. |
| `DSCP` | unsignedInt [:63] | - | W | 0 | DiffServ codepoint of probe packets. |
| `DataBlockSize` | unsignedInt [:1400] | bytes | W | 32 | Payload size in bytes of `ICMP` and `UDP` probes. |
| `QueryName` | string(256) | - | W | empty | Name queried by `DNS`. |
| `RecordType` | string | `A`, `AAAA` | W | A | Record type queried by `DNS`. |
| `URL` | URL | - | W | empty | URL fetched by `HTTP`. |
| `LatencyThreshold` | unsignedInt | microseconds | W | 0 | 95th percentile round trip in microseconds above which a window is degraded. 0 disables the latency check. |
| `LossThreshold` | unsignedInt [:100] | percent | W | 0 | Loss in percent above which a window is degraded. 0 disables the loss check. |
| `AutoPathTrace` | boolean | - | W | false | Runs `#.PathTrace()` to this target when it becomes degraded and reports the result with `Degraded!`. |
| `Status` | string | `Disabled`, `Measuring`, `Error_CannotResolveHostName`, `Error_NoRouteToHost`, `Error_NotPermitted`, `Error_Other` | R | - | Whether the target is being measured. |
| `Method` | string(32) | - | R | - | How the last probe was made, for example ICMPv4Datagram, ICMPv6Raw, TCPv6 or DNSv4. |
| `ResolvedAddress` | IPAddress | - | R | - | Address the last probe went to. |

### `Device.X_ISPX-CO_Reflex.Target.{i}.Degraded!` (event)

Sent on the first degraded window after a healthy one.

| Argument | Type | Units, values | Default | Description |
|---|---|---|---|---|
| `WindowEnd` | dateTime | - | - | When the degraded window closed. |
| `Metric` | string | `Loss`, `Latency` | - | Which threshold was crossed. When both are, `Loss`. |
| `Value` | unsignedInt | - | - | The window's loss in percent or p95 round trip in microseconds. |
| `Threshold` | unsignedInt | - | - | The threshold crossed, in the units of `Value`. |
| `PathTrace` | string | - | - | With `#.AutoPathTrace`: the hops, as comma-separated address/loss percent/average round trip in microseconds triples, nearest first; otherwise empty. |

### `Device.X_ISPX-CO_Reflex.Target.{i}.Recovered!` (event)

Sent on the first healthy window after degraded ones.

| Argument | Type | Units, values | Default | Description |
|---|---|---|---|---|
| `WindowEnd` | dateTime | - | - | When the first healthy window closed. |
| `DegradedSeconds` | unsignedInt | seconds | - | How long the target was degraded, in seconds. |

## `Device.X_ISPX-CO_Reflex.Target.{i}.Result.`

The last closed window. Round trip times are in microseconds, as in the *Detailed parameters of Device.IP.Diagnostics.IPPing.

| Parameter | Type | Units, values | Access | Default | Description |
|---|---|---|---|---|---|
| `WindowEnd` | dateTime | - | R | - | When the window closed. |
| `Sent` | unsignedInt | - | R | - | Probes sent in the window. |
| `Received` | unsignedInt | - | R | - | Probes answered within `#.Timeout`. |
| `Lost` | unsignedInt | - | R | - | Probes with no answer within `#.Timeout`. |
| `Errors` | unsignedInt | - | R | - | Probes that could not be sent. Counted apart from loss: they say the agent could not measure, not that the network dropped anything. |
| `MinimumRTT` | unsignedInt | microseconds | R | - | Shortest round trip in microseconds; 0 if nothing was answered. |
| `AverageRTT` | unsignedInt | microseconds | R | - | Mean round trip in microseconds. |
| `MaximumRTT` | unsignedInt | microseconds | R | - | Longest round trip in microseconds. |
| `P95RTT` | unsignedInt | microseconds | R | - | 95th percentile round trip in microseconds, nearest rank over the window's answered probes. |
| `P99RTT` | unsignedInt | microseconds | R | - | 99th percentile round trip in microseconds. |
| `Jitter` | unsignedInt | microseconds | R | - | Mean absolute difference in microseconds between the round trips of consecutive answered probes, in sending order. |
| `Degraded` | boolean | - | R | - | Whether the window crossed `#.LatencyThreshold` or `#.LossThreshold`. |
| `DNSTime` | unsignedInt | microseconds | R | - | `HTTP` only: name resolution time in microseconds of the last successful fetch. |
| `ConnectTime` | unsignedInt | microseconds | R | - | `HTTP` only: TCP connection time in microseconds. |
| `TLSTime` | unsignedInt | microseconds | R | - | `HTTP` only: TLS handshake time in microseconds. |
| `StatusCode` | unsignedInt [:999] | - | R | - | `HTTP` only: HTTP status of the last fetch. |

## `Device.X_ISPX-CO_Reflex.Target.{i}.History.`

The last `##.HistoryWindows` closed windows, oldest first, as lists of equal length in the manner of Device.PeriodicStatistics.SampleSet.{i}.Parameter.{i}.Values. An element is empty where a window had nothing to measure.

| Parameter | Type | Units, values | Access | Default | Description |
|---|---|---|---|---|---|
| `WindowEnd` | list of dateTime | - | R | - | When each window closed. |
| `Sent` | list of unsignedInt | - | R | - | `#.Result.Sent` per window. |
| `Lost` | list of unsignedInt | - | R | - | `#.Result.Lost` per window. |
| `Errors` | list of unsignedInt | - | R | - | `#.Result.Errors` per window. |
| `AverageRTT` | list of unsignedInt | microseconds | R | - | `#.Result.AverageRTT` per window, in microseconds. |
| `P95RTT` | list of unsignedInt | microseconds | R | - | `#.Result.P95RTT` per window, in microseconds. |
| `MaximumRTT` | list of unsignedInt | microseconds | R | - | `#.Result.MaximumRTT` per window, in microseconds. |
| `Jitter` | list of unsignedInt | microseconds | R | - | `#.Result.Jitter` per window, in microseconds. |

## `Device.X_ISPX-CO_Reflex.Collector.`

HTTP push of each window as TR-181 Bulk Data JSON (NameValuePair encoding) with this model's parameter names. After an outage every window still in the history is sent, oldest first, several to a request.

| Parameter | Type | Units, values | Access | Default | Description |
|---|---|---|---|---|---|
| `Enable` | boolean | - | W | false | Enables or disables the push. |
| `URL` | URL | - | W | empty | Collector URL. HTTP MUST be supported; HTTPS in builds that carry TLS. IPv6 literals are bracketed. |
| `Token` | string(256) | reads back empty | W | empty | Bearer token sent to the collector. |
| `Status` | string | `Disabled`, `Delivering`, `Error_Unreachable`, `Error_Rejected` | R | - | State of the push. |
| `LastDelivery` | dateTime | - | R | - | When a window was last accepted by the collector. |
| `PendingWindows` | unsignedInt | - | R | - | Windows held for the collector. |
| `DroppedWindows` | unsignedInt | - | R | - | Windows that left the history undelivered since the agent started. |

## `Device.X_ISPX-CO_Reflex.Pack.`

The pack the agent collects with (docs/packs.md): a recipe of commands, files and logs read on their own intervals, templates that turn their output into records, and the named values those become. The values are the pack's own and are reported beside this model's; this object says how the collection itself went. Present only when the agent has a pack.

| Parameter | Type | Units, values | Access | Default | Description |
|---|---|---|---|---|---|
| `Name` | string(64) | - | R | - | The pack's name, for example broadcom-wl. |
| `Status` | string | `Collecting`, `Error_Recipe`, `Error_NothingToCollect`, `Error_Partial` | R | - | Collecting, or why not. |
| `Items` | unsignedInt | - | R | - | Collection items after the recipe's variables were expanded. |
| `ItemsFailed` | unsignedInt | - | R | - | Items whose last command failed or whose file could not be read. |
| `FailedItems` | list of string | - | R | - | The items that failed, each as its ID and why, such as ''acs.wl0:NotFound''. Why is one of ''NotFound'' (the program is not on the gateway), ''Exit'' (it ended with an error), ''Timeout'' (it was stopped at its time limit) or ''Unreadable'' (the file could not be read). |
| `CollectMS` | unsignedInt | - | R | - | Milliseconds spent collecting during the window. |
