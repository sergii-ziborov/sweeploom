# GPU, iGPU, dGPU and NPU in the Overview

The Overview GPU tile and the GPU modal (Overview > GPU) read Windows performance counters and a
few device facts. Nothing is sent anywhere, and nothing runs on the UI thread.

## What is shown

- **GPU tile.** It names the adapter it reports. With one GPU that is that GPU. With two or more it
  is the one with the highest mean load over its last 10 samples; when all are idle, the discrete
  GPU comes first, then the integrated one. The sub line shows the busiest engine and the memory
  in use ("3D - 2.4 GB shared" for an iGPU, "1.1 GB VRAM" for a dGPU).
- **NPU tile.** Shown only when the PC has an NPU (not in the App Store edition, and dropped on
  narrow windows). It opens the NPU tab of the GPU modal.
- **GPU modal.** Tabs: Overview (one row per device, with kind, load, memory and the first
  problem), Engines (one card per adapter), Apps (with a GPU column) and NPU (only when an NPU has
  been seen).

## What changed in the numbers

- The NPU is no longer part of the GPU total. `total_pct`, the engine list, the adapter list and
  the per-process list exclude it; the NPU has its own reading.
- An iGPU has little memory of its own. Its memory is the shared pool it borrows from system RAM;
  the slice set aside at boot is shown separately.
- History and Rewind record the GPU total only. From this build on that total excludes the NPU;
  frames recorded earlier may include NPU load. The NPU is not recorded: a rewound NPU tile reads
  "Not recorded", and the NPU chart offers the recent live line only.

## Problems it reports

| Problem | Rule |
|---|---|
| Memory nearly full | 90% or more of the adapter's own pool |
| Sustained load | mean of 90% or more over the last 30 readings (not seconds: the pace depends on the screen) |
| Driver resets | "Display" event 4101 in the System log within 30 days (warning when within 7 days) |
| Old driver | driver date older than 730 days |
| Device problem | Windows problem code: 10, 22, 28, 31, 43, 52, others as "code N" |
| Basic Render only | no real display adapter, only the Microsoft Basic Render Driver |

A reset event does not say which adapter reset, so it is shown on the only GPU, or else on the
first discrete GPU.

## Cost

Everything runs on the host sampler thread or a worker thread. Adapter enumeration runs when the set
of adapters changes or every 10 minutes; device lists and drivers every 60 seconds; device status
every 10 seconds; the System log query (about 50 ms) on its own short-lived thread every 10 minutes.
Per-adapter queries are cached so a sleeping discrete GPU is not woken.

## Shots

`SWEEPLOOM_SHOTS_FAKE=vitals` gives the fake host (iGPU, dGPU, NPU). `SWEEPLOOM_SHOTS_FAKE=gpu-problems`
adds a stopped GPU, a nearly full iGPU and a driver reset, for the `vitals-gpu-problems` shot.
