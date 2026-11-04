# 04-07 — System monitor, sensors and menu bar readouts

Covers: `monitorCPU`, `monitorGPU`, `monitorMemory`, `monitorNetwork`,
`monitorDisk`, `monitorPower`, `connectedDevices`, plus the sampling layer used
by the menu bar and the island.

Files: `Services/SystemMonitor/` (4 files, 2.5k L) and `Services/Metrics/`
(20 files, 4k L); UI `UI/MenuPanel/SystemSection`, `NetworkSection`,
`DiskSection`, `PowerSection`, `CPUCoreMatrix`, `Sparkline`, `MetricDetailView`.

---

## Sampling architecture

`SystemMonitor` is a single `ObservableObject` publishing `SystemSnapshot` on a
serial utility queue. It does **not** run one timer per metric. Instead:

- Each consumer declares what it needs (`SystemMonitorPanelNeeds`):
  system/CPU/GPU/memory/network/disk/power, temperatures, fan speed, peripheral
  batteries, connected devices.
- Consumers include: the open panel section, the island's visible detail, menu
  bar metric items, and enabled alerts.
- `SamplingPlan` merges the needs into a set of `MonitorSamplingKind`s.
- `MonitorSamplingPolicy` computes the timer cadence as the GCD of the needed
  strides, aligned to the chosen base interval (default 2 s). Fast consumers set
  a faster stride; slow ones keep the base.
- When nothing needs it, the timer is stopped — zero idle cost.
- A refresh already in flight coalesces new requests and optional GPU suppression
  (e.g. while a transient UI animation is running).
- History arrays are bounded (oldest → newest) for sparklines/graphs.

This is the right pattern to copy: **one scheduler, demand-driven cadence**, not
30 independent timers.

---

## CPU

`CPUCoreSampler`:
- `host_processor_info(PROCESSOR_CPU_LOAD_INFO)` gives per-logical-core ticks:
  user, system, idle, nice (UInt32).
- Usage = `(total - idle) / total` over the interval.
- Handles UInt32 rollover and resets (small backwards step = reset, large =
  rollover).
- A gap > 12.5 s makes the next sample a new baseline (nil), avoiding a spike
  after sleep.
- Values are returned in Mach processor order; `CPUCoreGroup` uses sysctl
  `perflevel` names (Super/Performance/Efficiency) to group/weight cores.
- Reset after pause.

Overall CPU usage comes from the same sampler (sum across cores) or
`host_statistics(HOST_CPU_LOAD_INFO)`; the snapshot carries `cpuUsage` and
`cpuCoreUsage` (cores only while the panel shows the CPU row).

Temperature:
- SMC keys selected by `TemperatureSensorSelector` (platform-specific tables,
  e.g. M4 Max fixtures in tests).
- Preferred CPU core sensors first, fallback set only when the preferred keys go
  silent.
- `SystemSnapshot` carries `cpuTemperatureReadAt` so a cached repeat is not
  mistaken for a fresh hot reading by the sustained-alert gate.

Process usage:
- `ProcessUsageService` samples per-process CPU/memory/energy via `libproc`
  (`proc_pidinfo`, `proc_pid_rusage`) and the responsible-process API.
- Groups helper processes under their responsible app (`ResponsibleProcess`).
- A breakdown row is shown when a metric is expanded; energy uses
  `ri_energy_nj` / power metrics where available.
- Bounded row count/caching; sampling stops when the detail closes.

---

## GPU

- IOKit `IOAccelerator` / `IOGPU` statistics (`PerformanceStatistics` dictionary)
  for utilization, in-use memory, renderer/tiler usage.
- No private framework for basic utilization; keys vary by GPU family, so the
  code probes and hides unavailable rows.
- Suppressed during transient UI (`suppressGPUReadsForTransientUI`) because GPU
  reads can be expensive and the panel animation would otherwise sample itself.

---

## Memory

`SystemSnapshot` carries:
- used, app-used, total, compressed, cached, swap used;
- pressure (`normal`/`warning`/`critical`/`unknown`) from
  `host_statistics64(HOST_VM_INFO)` pressure level;
- history.

Sources:
- `host_statistics64` with the VMStatisticsCompat rev3 struct (tags/compressor/
  external/internal pages), page size from `host_page_size`.
- `sysctl` for total memory, swap usage.
- App memory = anonymous + compressed? (computed from VM stats).
- The VM shim exists because the macOS 15 SDK struct predates newer fields; the
  Rust port needs the same layout discipline.

---

## Network

`NetworkSampler`:
- Reads cumulative interface byte counters (64-bit) from the kernel (sysctl
  `NET_RT_IFLIST2` / `if_msghdr2`), sum over active interfaces excluding loopback.
- Speed = delta / elapsed; a gap > 10 s resets the baseline to avoid a spike.
- Session totals accumulate since the app started watching.
- Per-process fallback: `nettop`-style process samples (`NetworkProcessSupport`)
  when interface counters are ambiguous (VPN, utun, loopback) or to attribute
  traffic; `NetworkCounterFallback` chooses.
- Local IP via `getifaddrs`; speed test via Cloudflare (`speed.cloudflare.com`)
  only when the user starts it.
- History arrays for up/down sparklines.

---

## Disk

`DiskSampler`:
- Capacity/available via `statfs`/`URLResourceValues`.
- Per-volume metadata via `diskutil info -plist` (cached; identity only changes on
  mount), BSD name, APFS container/physical store, removable/internal, SMART
  status where available.
- I/O rates via IOKit `IOBlockStorageDriver` statistics (bytes read/written),
  delta over time.
- Mount/unmount notifications rebuild the list; an hourly refresh self-heals
  remounts that swap BSD names.
- Disk health/alerts (`DiskProtectionService`) for low space and SMART warnings.
- Device backups category is used by the cleaner; the sampler just reports.

---

## Power and battery

`PowerSampler` / `PowerReading`:
- `IOPSCopyPowerSourcesInfo` / `IOPSGetPowerSourceDescription` for battery
  percentage, charging, time remaining, health, cycle count, adapter wattage.
- `AppleSmartBattery` IORegistry for raw capacity/voltage/amperage/temperature;
  `MaxCapacityProbe` reads design/nominal capacity and refreshes if stale.
- Power draw in watts; system power history.
- Battery temperature via SMC; `batteryTemperatureReadAt` distinguishes cached.
- Low battery / high temperature alerts.
- Peripheral batteries: IOKit HID/Bluetooth for keyboards/mice/headphones;
  external devices may require Bluetooth permission; sampling only while the
  Power card or a menu bar metric needs it.

---

## Connected devices

`USBDeviceSampler`:
- IORegistry `IOUSBDevice`/`IOUSBHostDevice` tree; name, vendor/product id,
  serial, speed, class.
- Bluetooth accessories via IOBluetooth/CoreBluetooth where available.
- Listed only while the section is open or a menu bar item needs it.

---

## Alerts

`MonitorAlertService` + `SustainedAlertGate`:
- CPU load sustained above a threshold, CPU/GPU temperature, memory pressure,
  disk space, low battery, battery temperature.
- A condition must persist for a minimum duration (gate) before notifying, to
  avoid flapping; the read timestamps prevent a cached value from aging into a
  sustained alert.
- One notification per episode; re-arms after recovery.
- Notifications permission only when an alert is enabled.
- Alerts live in the hub as part of the metric feature; uninstalling the metric
  removes its alert.

---

## Menu bar readouts

`MenuBarRenderer` (1.3k L) + `StatusItemController`:
- A user can pin readings next to the status icon: CPU, GPU, memory, network,
  disk, power/battery, fan, temperature, clipboard preview.
- Styles: text, usage bar, segmented bar, sparkline/graph, stacked label,
  temperature; memory has its own styles (used %, pressure, app memory).
- Each metric is an independent `NSStatusItem` with a stable autosave name, or
  combined into a group (metric + temperature).
- Rendering is custom (`NSImage`/text drawing) and pixel-aware: menu bar height,
  font, monospaced digits, color thresholds, dark/light appearance.
- Refresh is driven by `SystemMonitor.$snapshot` but only while a metric is
  enabled; unchanged icons are memoized by a state key.
- Clicking a metric opens a detail popover anchored to that item, switching
  anchors without closing the panel incorrectly.
- Placement recovery: if macOS drops/hides the item, re-opening the app rebuilds
  it; a crowded/notched menu bar can push it off-screen, so recovery verifies the
  frame is in the menu bar band, not just intersecting a screen.
- The main status item can step aside when metrics are shown (optional), and the
  Dynamic Island can replace it.

**Port note:** menu bar rendering is deceptively expensive. Build a small
`StatusItem` abstraction that can render an attributed string/image and update
without recreating the item; then port one metric at a time.

---

## Rust mapping

| Need | Crate / FFI |
|---|---|
| CPU ticks / VM stats | `mach2` (`host_processor_info`, `host_statistics64`), `libc` |
| Process info / energy | `libproc` FFI (`proc_pidinfo`, `proc_pid_rusage`), `sysinfo` fallback |
| GPU stats | `io-kit-sys` (`IOServiceMatching("IOAccelerator")`, `IORegistryEntryCreateCFProperty`) |
| Network counters | `libc` `sysctl` (`NET_RT_IFLIST2`), `getifaddrs`; `pnet`/`network-interface` for names |
| Disk capacity/I/O | `libc` `statfs`, `io-kit-sys` block storage statistics |
| Battery/power | `io-kit-sys` `IOPSCopyPowerSourcesInfo`, IORegistry `AppleSmartBattery` |
| SMC temperatures/fans | raw IOKit + `SMCParamStruct` |
| Bluetooth/USB | `objc2-io-bluetooth`, `objc2-core-bluetooth`, IORegistry |
| Alerts | `objc2-user-notifications` |
| Menu bar drawing | `objc2-app-kit` (`NSStatusItem`, `NSImage`, `NSAttributedString`) |

**Port order:** CPU + memory + network (no special hardware) → disk → power →
temperatures/SMC → GPU → peripherals → fan control. Each sampler should be a
pure struct + a platform reader trait so it can be tested with fixtures (the
upstream has `M4MaxTemperatureFixtures` and many metric tests).
