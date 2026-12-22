# OSV results explorer

## Scope

Rework **Watch → Packages → Project** into a compact, searchable results explorer. A project in this view means a folder containing resolved dependencies, not only a folder registered in SweepLoom's project list. Preserve recursive discovery, the existing scan flow, and the current visual language.

The default hierarchy is **folder → package and installed version → advisory**. Add package and severity groupings, a compact analytical summary, advisory detail dialogs, and a list that receives the remaining viewport height. Do not introduce a master-detail route or separate result tabs.

## Result model and counting

Build the explorer from the completed OSV `Report`; regrouping, searching, filtering, expanding, and opening details must not rescan or send network requests.

A folder group comes from each hit's `used_in` paths. Display the folder's name and its path relative to the selected scan root. For the root itself, display its own name. Keep full absolute paths local and show them only in the interface, such as the folder tooltip or advisory dialog; never send them to OSV.

The same package version can occur in several folders and remains visible in each relevant folder group. Global counters deduplicate by `(ecosystem, package, version, advisory id)` so those occurrences are counted once. Folder counters deduplicate within that folder. Vulnerabilities and `Kind::Unmaintained` notices have separate totals; informational notices are not vulnerabilities.

For severity, use `Critical`, `High`, `Medium`, `Low`, and a distinct `Unknown`. Never fold `Unknown` into `Low`. Missing advisory details mean **details unavailable**, not **no fix available** and not a clean result.

## Screen layout

Keep the existing folder selector and scan action. Below them, replace the tall summary cards and permanently visible technical notes with:

1. A compact summary strip containing checked package versions, unique vulnerabilities, unmaintained notices, affected folders, and a stacked severity bar with `Unknown` as its own segment.
2. A horizontal ecosystem distribution chart. Its counts use the same globally deduplicated finding identity as the summary.
3. A single toolbar with grouping (`Folders`, `Packages`, `Severity`), text search, severity filter, and expand/collapse controls.
4. A hierarchical results surface that fills all remaining space.

The summary and chart reflect the active search and severity filter; the checked-package total continues to describe the scan. Search covers folder paths, package names and versions, advisory ids, aliases, and summaries. Filtering and grouping reuse the in-memory report.

Only the results surface scrolls. Do not add a page-level scroll area. Use a virtualized table/list so rendering cost depends on visible rows rather than total findings. Keep its vertical scrollbar always visible when overflow is possible, including a short window. The toolbar, column headings, and analytical summary remain stationary. Expansion state follows the stable identity of a group, not its row index.

Folder groups show relative location and deduplicated finding counts. Package groups show ecosystem, installed version, number of folders, and severity counts. Severity groups contain the same package/version and advisory descendants without changing global deduplication. Within a folder, group rows by ecosystem + package + installed version, then list each advisory as a selectable child row.

## Advisory details

Selecting an advisory row opens the existing application modal surface. The dialog contains, when supplied by OSV:

- id, summary, full description, kind, severity band, CVSS vector and derived score;
- ecosystem, package, installed version, and available fixed releases;
- every folder in which this exact package version produced the finding;
- aliases, published and modified dates;
- an OSV link and validated source reference links.

The dialog has its own bounded scrolling and a clear close action. Long descriptions and folder lists must not resize it beyond the viewport. Empty fields are labelled unavailable. In particular, an unfetched advisory body displays its id and package context plus **Details unavailable**; it must not claim that no fix exists.

## OSV details and cache

Extend the cached `Advisory` with a bounded plain-text description and bounded validated `http`/`https` references. Reject other URL schemes and do not turn local paths into links. Preserve the existing advisory size, range, alias, and time-to-live limits.

Move the GUI project-check path to the existing `scale::query` + `OsvCache` flow rather than creating a second cache or retaining the 40-detail hydration cap in `ask::resolve`. Keep local package collection and `used_in` attribution, convert `QueryOutcome` into the existing report/hit model, and preserve partial-result notes. Details are hydrated during the background scan and reused from cache on later scans. The existing hydration and request budgets remain explicit: an advisory whose body could not be fetched remains visibly undetailed and can be completed by a later scan, rather than blocking the whole result.

Store the cache at `<user cache>/sweeploom/osv.json`, falling back to `<app data>/osv.json` when no user cache directory exists. The file contains package identities, versions, and advisory bodies only, never folder paths. Load and save it on the background job, propagate save failures as non-fatal partial-result notes, and preserve the atomic write behavior.

Raise the cache format version from 1 to 2. Version-1 records lack the new detail fields and must be treated as incomplete; a version mismatch may therefore start with an empty cache once. This loses no user data or settings.

## Empty, partial, and large results

An empty filtered result says that no findings match and offers a way to clear search/filters. A clean completed scan remains distinct from an unchecked or partial scan. Technical notes move into a collapsed disclosure below the summary so they remain accessible without taking list space by default.

Long paths truncate with the full value available on hover. Missing details, stale cache answers, request failures, hydration deferrals, and lockfile errors retain truthful notes. Virtualization must preserve nested expansion, modal selection, keyboard focus, and scrolling at both the existing large result size and a short viewport.

## Verification

Add focused tests for:

- global and per-folder deduplication, separate unmaintained counts, and `Unknown` severity;
- folder labels relative to the selected root and the root folder's own name;
- all three groupings, search/filter interactions, and clearing filters;
- stable expansion identities and virtualization with nested rows;
- detailed versus unavailable advisory presentation, including the no-fix distinction;
- advisory description/reference parsing, URL validation, cache round-trip, and version-1 invalidation;
- GUI query conversion, cache-path selection, save-failure notes, and preservation of recursive discovery.

Run focused tests first, then formatting, `cargo test --workspace --locked`, and the repository line-budget check. Build the release application and inspect the actual window: switch groupings, search and filter, expand nested results, scroll a large list, open and scroll an advisory dialog, and resize to a short viewport. Commit without co-authorship. Publish only after the owner inspects the new Packages screen.
