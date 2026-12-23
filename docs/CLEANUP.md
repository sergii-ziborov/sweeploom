# Desktop Cleanup sources

[README](../README.md) · [All docs](../README.md#documentation)

Cleanup is one screen, the Explorer. It shows the last scan you ran and nothing
else: **nothing scans in the background**. A disk walk starts only from Scan,
Rescan, "Scan this folder" in a row's menu, Disks › Scan, and Choose folder in
the App Store edition. Scan has a Stop button, and a stopped walk leaves the last
scan on screen. The header pill says "Scanning · 1.2M items" while a walk runs
and opens a menu with the progress, Open Explorer and Stop scan.

Sizes use allocated blocks, not sparse-file capacities. Missing or unreadable
measurements remain unknown or partial; they do not become exact zeroes. A
folder the walk could not list is marked partial together with the folders
above it, so every folder that was read in full still gets a Change value. The
quiet line "N folders could not be read" lists them.

## Filters

A row of chips over the table chooses what it shows. The first seven are
predicates over the saved scan and cost no I/O; each chip carries the size of its
matches, with a lower bound ("≥ 29.3 GB") when a catalog folder was not split
out in the scan. Only the outermost match counts, so nothing is counted twice.

| Chip | What it shows |
| --- | --- |
| All | The whole tree |
| Build output | target, node_modules, dist… inside a discovered project (Safety column) |
| Projects | Discovered project folders |
| Packages | npm, pip, Cargo, Gradle, NuGet, Go… caches from the catalog |
| Caches | Other cache folders, outside projects and Packages |
| AI models | Hugging Face, LM Studio, Whisper… model folders; Ollama's list by button |
| Archives | Backups, logs, toolchains, Downloads, the Trash, zip / iso / disk images |
| Docker, Xcode | Their disk folders from the scan; their objects from the tool's CLI |

Docker and Xcode read their CLI once, when the chip is first picked, and again
only by their Refresh button. Ollama's models are listed by "List Ollama
models". The Kind column names what the scan knows (Project · Git, Build
output, Package cache · npm, Cache, Contains 12 projects) and stays empty for
folders it does not know. Change compares finished scans of the same kind and is
hidden when there is no earlier scan to compare.

Clean generated… on a selection checks the projects under it first (off the UI
thread), then asks for confirmation; package caches the scan measured join it.
Move to the Recycle Bin and every confirmation keep their safety checks.

## Native sources

| Source | Sources and granularity | Action |
| --- | --- | --- |
| Docker | Individual images, stopped containers, unused volumes and old build cache | Native Docker operations; in-use objects are protected |
| iOS Simulator | Individual devices and removable runtimes | Native simctl delete/erase, with running-device checks |
| Build & packages | DerivedData by project; iOS/watchOS/tvOS support by version; npm/npx, pnpm, Yarn, Bun, Python, Cargo, Gradle, NuGet, Go, Homebrew, Playwright/Puppeteer, SwiftPM and other download caches | Confirm generated cleanup, or move selected paths to Trash |
| App & browser caches | User application caches and exact cache subdirectories in browser, IDE and Electron profiles | Generated cleanup for recognized cache paths; Trash for other application caches |
| AI models | Ollama by model, Hugging Face by repository/dataset, LM Studio, PyTorch, Whisper and Core ML downloads | Ollama's local API, or Trash for individual downloaded model directories/files |
| Archives & large data | Xcode release archives, device backups, large downloads/installers, logs, Maven artifacts, Rust toolchains and Node versions | Trash for user data; rustup uninstall for individual inactive/nondefault compilers |

Android devices/SDK images and virtual machines are measured and offered for
Finder inspection, with guidance to their native manager. They are not treated
as generated caches. The macOS Trash is also visible for inspection.

Each row shows its origin path or native object ID, size, file count when known,
history change and the consequence of removing it. Filtering and select-all apply
to the visible rows. Selection can be used to reveal inspect-only items in Finder;
only eligible items are passed to a cleanup confirmation.

Project output also offers confirmed permanent deletion for eligible filesystem
paths. Standard uses one post-order walk; Fast uses up to four workers. Both run
in the background with cancellation and truthful partial results. On Windows,
only paths that actually fail with a locking error enter the separate exact-process
confirmation flow. A mixed selection keeps valid targets and names skipped roots
before confirmation. The **What can I do?** panel explains Clean generated,
Recycle Bin and permanent deletion independently for the selection and each row:
a generated-cleanup blocker does not by itself forbid an eligible manual action.
Native Docker, Ollama, simulator and similar managed objects retain their native
operations instead of raw permanent filesystem deletion.

Ollama's on-disk manifests are visible while its server is offline. Start Ollama
and refresh to enable native removal. The app uses only `127.0.0.1:11434`, checks
loaded models and the selected model digest again before removal, and leaves
shared layer management to Ollama. Per-model sizes can overlap and are not a
promise of space freed.

File cleanup checks live cwd, executable and command argument paths. Generated
cleanup also revalidates metadata revisions. Partial scans never authorize
generated removal. Rustup inventory disables automatic toolchain installation;
active/default compilers are protected. Archives, backups and downloaded models
are not assumed regenerable. Trash can be restored in Finder; its space remains
occupied until the user empties it.

Source contracts: [npm cache](https://docs.npmjs.com/cli/cache/),
[Cargo home](https://doc.rust-lang.org/cargo/guide/cargo-home.html),
[NuGet cache folders](https://learn.microsoft.com/en-us/nuget/consume-packages/managing-the-global-packages-and-cache-folders),
[Gradle caches](https://docs.gradle.org/current/userguide/directory_layout.html),
[Playwright browser binaries](https://playwright.dev/docs/browsers),
[Hugging Face cache](https://huggingface.co/docs/huggingface_hub/main/guides/manage-cache),
[Ollama loaded models](https://docs.ollama.com/api/ps).
