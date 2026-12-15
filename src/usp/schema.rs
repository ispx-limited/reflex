// Generated from docs/reflex-1-0-0.xml by scripts/dm-schema.py; edit the
// XML and regenerate, never this file.

use super::model::{Command, Event, Object, Param};

pub const OBJECTS: &[Object] = &[
    Object {
        path: "Device.X_ISPX-CO_Reflex.",
        multi: false,
        writable: false,
        unique_keys: &[],
        params: &[
            Param {
                name: "Enable",
                ty: 2,
                writable: true,
            },
            Param {
                name: "Status",
                ty: 8,
                writable: false,
            },
            Param {
                name: "Version",
                ty: 8,
                writable: false,
            },
            Param {
                name: "WindowSeconds",
                ty: 9,
                writable: true,
            },
            Param {
                name: "HistoryWindows",
                ty: 9,
                writable: true,
            },
            Param {
                name: "Resolver",
                ty: 8,
                writable: true,
            },
            Param {
                name: "TargetNumberOfEntries",
                ty: 9,
                writable: false,
            },
        ],
        commands: &[
            Command {
                name: "PathTrace()",
                is_async: true,
                inputs: &[
                    "Host",
                    "ProtocolVersion",
                    "MaxHops",
                    "ProbesPerHop",
                    "Timeout",
                ],
                outputs: &[
                    "Status",
                    "ResolvedAddress",
                    "Hop.{i}.Host",
                    "Hop.{i}.Address",
                    "Hop.{i}.Sent",
                    "Hop.{i}.Lost",
                    "Hop.{i}.MinimumRTT",
                    "Hop.{i}.AverageRTT",
                    "Hop.{i}.MaximumRTT",
                ],
            },
            Command {
                name: "HTTPTest()",
                is_async: true,
                inputs: &["URL", "ProtocolVersion", "Timeout"],
                outputs: &[
                    "Status",
                    "StatusCode",
                    "DNSTime",
                    "ConnectTime",
                    "TLSTime",
                    "TimeToFirstByte",
                    "TotalTime",
                    "BytesReceived",
                ],
            },
            Command {
                name: "ProbeNow()",
                is_async: true,
                inputs: &["Target"],
                outputs: &["Status", "RTT"],
            },
        ],
        events: &[],
    },
    Object {
        path: "Device.X_ISPX-CO_Reflex.Identity.",
        multi: false,
        writable: false,
        unique_keys: &[],
        params: &[
            Param {
                name: "SerialNumber",
                ty: 8,
                writable: false,
            },
            Param {
                name: "MACAddress",
                ty: 8,
                writable: false,
            },
        ],
        commands: &[],
        events: &[],
    },
    Object {
        path: "Device.X_ISPX-CO_Reflex.Vantage.",
        multi: false,
        writable: false,
        unique_keys: &[],
        params: &[
            Param {
                name: "IPv4Interface",
                ty: 8,
                writable: false,
            },
            Param {
                name: "IPv4Address",
                ty: 8,
                writable: false,
            },
            Param {
                name: "IPv4AddressScope",
                ty: 8,
                writable: false,
            },
            Param {
                name: "IPv4Gateway",
                ty: 8,
                writable: false,
            },
            Param {
                name: "IPv6Interface",
                ty: 8,
                writable: false,
            },
            Param {
                name: "IPv6Address",
                ty: 8,
                writable: false,
            },
            Param {
                name: "IPv6AddressScope",
                ty: 8,
                writable: false,
            },
            Param {
                name: "IPv6Gateway",
                ty: 8,
                writable: false,
            },
            Param {
                name: "Resolver",
                ty: 8,
                writable: false,
            },
            Param {
                name: "ResolverSource",
                ty: 8,
                writable: false,
            },
            Param {
                name: "ICMPv4Method",
                ty: 8,
                writable: false,
            },
            Param {
                name: "ICMPv6Method",
                ty: 8,
                writable: false,
            },
            Param {
                name: "PathTraceMethod",
                ty: 8,
                writable: false,
            },
            Param {
                name: "USPBroker",
                ty: 2,
                writable: false,
            },
        ],
        commands: &[],
        events: &[],
    },
    Object {
        path: "Device.X_ISPX-CO_Reflex.Target.{i}.",
        multi: true,
        writable: true,
        unique_keys: &["Alias"],
        params: &[
            Param {
                name: "Enable",
                ty: 2,
                writable: true,
            },
            Param {
                name: "Alias",
                ty: 8,
                writable: true,
            },
            Param {
                name: "Type",
                ty: 8,
                writable: true,
            },
            Param {
                name: "Host",
                ty: 8,
                writable: true,
            },
            Param {
                name: "Port",
                ty: 9,
                writable: true,
            },
            Param {
                name: "ProtocolVersion",
                ty: 8,
                writable: true,
            },
            Param {
                name: "Interval",
                ty: 9,
                writable: true,
            },
            Param {
                name: "Timeout",
                ty: 9,
                writable: true,
            },
            Param {
                name: "DSCP",
                ty: 9,
                writable: true,
            },
            Param {
                name: "DataBlockSize",
                ty: 9,
                writable: true,
            },
            Param {
                name: "QueryName",
                ty: 8,
                writable: true,
            },
            Param {
                name: "RecordType",
                ty: 8,
                writable: true,
            },
            Param {
                name: "URL",
                ty: 8,
                writable: true,
            },
            Param {
                name: "LatencyThreshold",
                ty: 9,
                writable: true,
            },
            Param {
                name: "LossThreshold",
                ty: 9,
                writable: true,
            },
            Param {
                name: "AutoPathTrace",
                ty: 2,
                writable: true,
            },
            Param {
                name: "Status",
                ty: 8,
                writable: false,
            },
            Param {
                name: "Method",
                ty: 8,
                writable: false,
            },
            Param {
                name: "ResolvedAddress",
                ty: 8,
                writable: false,
            },
        ],
        commands: &[],
        events: &[
            Event {
                name: "Degraded!",
                args: &["WindowEnd", "Metric", "Value", "Threshold", "PathTrace"],
            },
            Event {
                name: "Recovered!",
                args: &["WindowEnd", "DegradedSeconds"],
            },
        ],
    },
    Object {
        path: "Device.X_ISPX-CO_Reflex.Target.{i}.Result.",
        multi: false,
        writable: false,
        unique_keys: &[],
        params: &[
            Param {
                name: "WindowEnd",
                ty: 3,
                writable: false,
            },
            Param {
                name: "Sent",
                ty: 9,
                writable: false,
            },
            Param {
                name: "Received",
                ty: 9,
                writable: false,
            },
            Param {
                name: "Lost",
                ty: 9,
                writable: false,
            },
            Param {
                name: "Errors",
                ty: 9,
                writable: false,
            },
            Param {
                name: "MinimumRTT",
                ty: 9,
                writable: false,
            },
            Param {
                name: "AverageRTT",
                ty: 9,
                writable: false,
            },
            Param {
                name: "MaximumRTT",
                ty: 9,
                writable: false,
            },
            Param {
                name: "P95RTT",
                ty: 9,
                writable: false,
            },
            Param {
                name: "P99RTT",
                ty: 9,
                writable: false,
            },
            Param {
                name: "Jitter",
                ty: 9,
                writable: false,
            },
            Param {
                name: "Degraded",
                ty: 2,
                writable: false,
            },
            Param {
                name: "DNSTime",
                ty: 9,
                writable: false,
            },
            Param {
                name: "ConnectTime",
                ty: 9,
                writable: false,
            },
            Param {
                name: "TLSTime",
                ty: 9,
                writable: false,
            },
            Param {
                name: "StatusCode",
                ty: 9,
                writable: false,
            },
        ],
        commands: &[],
        events: &[],
    },
    Object {
        path: "Device.X_ISPX-CO_Reflex.Target.{i}.History.",
        multi: false,
        writable: false,
        unique_keys: &[],
        params: &[
            Param {
                name: "WindowEnd",
                ty: 8,
                writable: false,
            },
            Param {
                name: "Sent",
                ty: 8,
                writable: false,
            },
            Param {
                name: "Lost",
                ty: 8,
                writable: false,
            },
            Param {
                name: "Errors",
                ty: 8,
                writable: false,
            },
            Param {
                name: "AverageRTT",
                ty: 8,
                writable: false,
            },
            Param {
                name: "P95RTT",
                ty: 8,
                writable: false,
            },
            Param {
                name: "MaximumRTT",
                ty: 8,
                writable: false,
            },
            Param {
                name: "Jitter",
                ty: 8,
                writable: false,
            },
        ],
        commands: &[],
        events: &[],
    },
    Object {
        path: "Device.X_ISPX-CO_Reflex.Collector.",
        multi: false,
        writable: false,
        unique_keys: &[],
        params: &[
            Param {
                name: "Enable",
                ty: 2,
                writable: true,
            },
            Param {
                name: "URL",
                ty: 8,
                writable: true,
            },
            Param {
                name: "Token",
                ty: 8,
                writable: true,
            },
            Param {
                name: "Status",
                ty: 8,
                writable: false,
            },
            Param {
                name: "LastDelivery",
                ty: 3,
                writable: false,
            },
            Param {
                name: "PendingWindows",
                ty: 9,
                writable: false,
            },
            Param {
                name: "DroppedWindows",
                ty: 9,
                writable: false,
            },
        ],
        commands: &[],
        events: &[],
    },
    Object {
        path: "Device.X_ISPX-CO_Reflex.Pack.",
        multi: false,
        writable: false,
        unique_keys: &[],
        params: &[
            Param {
                name: "Name",
                ty: 8,
                writable: false,
            },
            Param {
                name: "Status",
                ty: 8,
                writable: false,
            },
            Param {
                name: "Items",
                ty: 9,
                writable: false,
            },
            Param {
                name: "ItemsFailed",
                ty: 9,
                writable: false,
            },
            Param {
                name: "FailedItems",
                ty: 8,
                writable: false,
            },
            Param {
                name: "CollectMS",
                ty: 9,
                writable: false,
            },
        ],
        commands: &[],
        events: &[],
    },
];
