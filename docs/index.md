---
title: "reflex docs: quality of experience from the gateway"
hide:
  - toc
---

<section class="ispx-home" markdown>
<div class="ispx-home__copy" markdown>

<h1 class="ispx-sr-only">reflex</h1>

<p class="reflex-logo">
  <img class="reflex-logo__light" src="assets/images/reflex-light.png" alt="reflex">
  <img class="reflex-logo__dark" src="assets/images/reflex-dark.png" alt="" aria-hidden="true">
</p>

<p class="ispx-kicker">An agent an ISP installs on its subscribers' gateways, to see the line and the Wi-Fi as the home does.</p>

<div class="ispx-actions" markdown>
[Get started](guides/quickstart.md){ .ispx-btn .ispx-btn--primary }
[Install it on a gateway](guides/container.md){ .ispx-btn .ispx-btn--ghost }
</div>

<div class="ispx-signal__chips">
  <span class="ispx-chip">OCI container</span>
  <span class="ispx-chip">USP Service</span>
  <span class="ispx-chip">TR-181 Bulk Data</span>
  <span class="ispx-chip">IPv4 and IPv6</span>
</div>

</div>
</section>

## What it tells you

<div class="ispx-card-grid" markdown>

<div class="ispx-card" markdown>
### How the line is doing
Latency, loss and jitter over ICMP, TCP and STAMP, DNS lookups and HTTP fetches, summarised every few minutes. A target that degrades can be traced.
</div>

<div class="ispx-card" markdown>
### How the Wi-Fi is doing
On Broadcom radios: channel load and noise, the channels around it, and each client's signal, rates and retries.
</div>

<div class="ispx-card" markdown>
### How the gateway is doing
Memory, CPU, interfaces, wired ports, and which device is behind which port.
</div>

<div class="ispx-card" markdown>
### Without tying you to an ACS
Results go over USP as part of the gateway's own data model, or over HTTP to any collector as TR-181 Bulk Data JSON.
</div>

</div>

## Three ways to run it

In order of preference. Use the first one the gateway can do.

| | What runs | Use it when |
|---|---|---|
| [Container](guides/container.md) | An OCI image, installed through the gateway's software module management | The gateway has an execution environment that takes OCI images |
| [Binary](guides/binary.md) | The same program, as a process of the firmware or in a vendor's own package | There is no such environment |
| [Script](guides/script.md) | A shell script and the gateway's own tools, which only collect | Nothing can be built for the gateway's processor |
