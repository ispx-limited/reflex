# USP

When a Broker's socket is present (`/var/run/usp/broker_controller_path`,
or `/run/usp/` as app environments mount it; `REFLEX_USP_SOCKET`
overrides), the agent registers `Device.X_ISPX-CO_Reflex.` with it and
serves Get, Set, Add and Delete of `Target` rows, GetInstances,
GetSupportedDM, the `ProbeNow()`, `HTTPTest()` and `PathTrace()` commands,
and the `Degraded!` and `Recovered!` events. `PathTrace()` needs no
privilege: it sends UDP probes with rising hop limits and reads the
routers' ICMP errors from the socket's error queue. With `AutoPathTrace`
on, a target that degrades is traced and the hops ride in its `Degraded!`
event.
A Set is validated like the configuration file, applied without a restart,
and written back to the file. Events and command results go to the
subscriptions the Broker places on the agent's
`Device.LocalAgent.Subscription.` table, so a Controller must subscribe to
`OperationComplete` for a command before it can call it, as obuspa
requires of any asynchronous command. Name each command in the
`ReferenceList`, such as `Device.X_ISPX-CO_Reflex.ProbeNow()`: obuspa
refuses the object's own path for this type of subscription.

To install it with the Broker's sockets, see [Container](container.md).

## Limits

- A Set is applied whole or not at all.
- Search expressions in paths are not supported.
- A Get returns what [packs](packs.md) read, but GetSupportedDM and
  GetInstances do not list those objects. Their paths are in each pack's
  `outputs` file.

## Herder

[`herder/`](https://github.com/ispx-limited/reflex/tree/main/herder) holds configuration for running reflex under
Herder, the ispx ACS, on USP gateways. reflex does not depend on it.
