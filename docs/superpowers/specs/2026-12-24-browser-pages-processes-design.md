# Browser Pages and Processes

## Scope

Replace the current Browser navigation and mixed Processes screen with exactly two top tabs: **Pages** and **Processes**. Remove **Later** from navigation and retire its pane/state from the running UI. Do not delete the user's locally saved Later URL data.

The current Trees and individual-process table become two presentations inside Processes: **Tree** and **Flat**. Preserve every existing process-inspection and helper-stop capability. Pages receives the full results surface rather than a 176 px block above the process table.

## Considered approaches

1. **Two tabs, with Tree / Flat inside Processes (chosen).** This gives pages and processes equal space and removes duplicate navigation without losing functionality.
2. Three tabs: Pages, Trees, Processes. This preserves the existing separation but keeps duplicate process navigation and does not satisfy the two-tab request.
3. Keep one Processes screen and only restyle the page block. This is smaller but retains the cramped layout and does not provide the requested tabs.

## Navigation and state

`BrowserPane` has two values: `Pages` and `Processes`. Pages is the default for a new Browser UI state. Existing layout-test and screenshot selectors use the new pane names; there is no persisted Browser pane preference to migrate.

The Processes header contains a Tree / Flat segmented control. Tree shows the existing browser-session aggregates, summary, selectable helpers and stop workflow. Flat shows the existing individual-process rows and resource columns. Their independent sort, selection, expansion and checked-helper state survive switching between Tree and Flat and between the two top tabs.

The Processes badge counts current browser-related processes. The Pages badge counts readable visible pages after the first title result; before that result it has no count badge. Later no longer contributes state or badges.

## Pages

Build a single full-height, virtualized hierarchy from the latest title snapshot:

- a window row shows the browser-window title, page count and expansion chevron;
- its page rows show active/visible status and the cleaned page title;
- window rows expand or collapse on click anywhere in the row;
- a page-row click opens the Inspector for the owning main browser process, using the PID supplied by the title reader;
- the tooltip explicitly says that the action opens the owning browser process, not the web page;
- no page URL is invented from a title. Pages contains no web-address links while the title model exposes only titles; a title alone is never rendered as a link.

Every actionable row has a pointing-hand cursor, a visible hover fill and a chevron or expansion indicator. Selection is distinct from hover. Long titles truncate with the complete title on hover. Window identity uses PID and window index. Page identity additionally uses the page's ordinal in that window's tab strip; position in the flattened rendered list is never an identity.

Only the hierarchy scrolls. It receives all remaining height, keeps its scrollbar available and preserves expansion and scroll position when refreshed data contains the same windows/pages. Empty, unreadable and timed-out states remain concise and truthful. The last good titles remain visible during a refresh or a bounded read timeout.

## Processes and click feedback

Flat rows retain Browser, Process, Address/window, PID, Memory, CPU and Remote where space permits. Tree retains its existing aggregate columns and controls.

Every row that opens the Inspector gets the same interaction language as Pages: hover fill, pointing-hand cursor and a right-edge chevron. A checkbox or real address link consumes its own click and does not also open the Inspector. Selected rows remain visually distinct from hovered rows. No passive text receives a clickable pointer.

## Refresh stability

Pages and Processes share the existing background `OpenTitles` reader and its five-second freshness budget. Switching between them does not clear the latest titles or cancel an in-flight read. Existing cleanup on entering the tray remains unchanged.

Do not schedule an additional title-refresh repaint when the cached request and titles are still fresh; the normal repaint caused by the tab click is unaffected. Apply a completed title result without resetting expansion, selection or scroll. Preserve stable window ordering and use stable secondary keys for process sorting so equal metrics do not shuffle rows. Existing process-sample deferral while scrolling remains in effect.

The current causes being removed are passive labels with no hover/click response, process rows whose click target has no hover feedback, title clearing on every non-Tabs pane selection, and the fixed-height page block competing with the process table.

## Data and compatibility

Reuse `sweeploom_tabs::Request`, `Titles`, `OpenTab`, process snapshots and the existing Inspector. Do not add a browser extension, native messaging host, URL inference or a second polling loop. The title reader stays off the UI thread and retains its three-second bound.

Windows behavior remains the source of real window/page titles. Unsupported platforms show the existing honest unavailable/empty states. No titles, URLs or process data are persisted or sent anywhere.

## Verification

Add focused tests proving:

- exactly Pages and Processes appear, Pages is the default, and Later is absent;
- Tree / Flat preserves the relevant sort, selection and checked-helper state;
- page grouping, stable identities, expansion and owning-process selection;
- hover/click responses for window, page and process rows, including checkbox/link click isolation;
- switching panes does not clear cached titles or restart a fresh read;
- refresh preserves expansion/selection and equal-metric process order;
- empty, timed-out and unreadable states retain the last good data where applicable;
- both panes fit short and large viewports and end in their scrolling results surface.

Run focused tests first, then formatting, Clippy with warnings denied, the full GUI suite and `git diff --check`. Build the release application, close any old project executable, launch the new binary and inspect Pages, Tree, Flat, hover, clicks, scrolling and live refresh. Publish `main` without co-authorship after verification, then report the exact running executable and commit.
