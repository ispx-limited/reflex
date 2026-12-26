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
How fast and how reliably the gateway reaches the places you choose, and where on the way it slows down.
</div>

<div class="ispx-card" markdown>
### How the Wi-Fi is doing
How crowded the channels are, and how well each device is connected. Needs a gateway with Broadcom Wi-Fi.
</div>

<div class="ispx-card" markdown>
### How the gateway is doing
How busy it is, and what is plugged into it.
</div>

<div class="ispx-card" markdown>
### With the systems you have
It works with the ACS or USP Controller you already run, or sends its reports straight to a server of yours.
</div>

</div>

## Three ways to run it

In order of preference. Use the first one the gateway can do.

| | What runs | Use it when |
|---|---|---|
| [Container](guides/container.md) | An app the ACS installs on the gateway, kept apart from its firmware | The gateway can run containers |
| [Binary](guides/binary.md) | The same program, built into the firmware or a vendor's own package | It cannot, or it takes only the vendor's format |
| [Script](guides/script.md) | A small script that reads the gateway and its Wi-Fi, and does not test the line | Neither will run on it |
