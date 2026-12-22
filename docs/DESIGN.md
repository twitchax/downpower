# downpower: design notes

**Status:** decisions settled through grilling round 4 (2026-11-16). PRD-0002, the status-report
ledger, is done. Event Notifications are PRD-0003 (ingest), PRD-0004 (the explorer) and PRD-0005
(fitness for duty), and PRD-0006 adds the fleet trends. What is still open, and what each open item
waits on, is under "Still open".

## Intent

**What.** A public, visual-first analysis of why US nuclear reactors lose output, broken down by cause
(heat and environmental derates, forced outages, refueling, end-of-cycle coastdowns, grid and
load-following, scrams). Alongside it sit the NRC Event Notifications: scrams, fitness-for-duty (FFD),
security, ESF actuations, and Part 21 defects.

**Why it is worth doing.** The heat-derate question has prior art, but all of it rests on data that is
plant-level, blind to cause, sampled once a day in the early morning, and ends in 2018. The NRC's daily
Power Reactor Status Reports carry a free-text reason for every unit on every day. Nobody has classified
those reasons at scale, and that classification is how downpower gets in.

**Output.** Visuals first. A paper follows only if the findings are novel.

## Prior art, and what it leaves open

| Work | What it did | What it left open |
|---|---|---|
| [Coffel & Mankin 2021, *ERL*](https://iopscience.iop.org/article/10.1088/1748-9326/abd4a8) | 61 US nuclear plants, 2007–2018, using EIA daily available capacity (derived from NRC), July–August only. Daily max dry-bulb air temperature plus runoff, with cooling type as a fixed effect. Thermal plants overall: +0.8–1.2 pp curtailment per °C at peak. | No cause labels: forced outages, coastdowns and load-following are counted as heat. Plant-level, not unit-level. No water temperature and no wet-bulb. No separation of permit or tech-spec limits from efficiency loss. Ends in 2018. |
| [Linnerud et al. 2011](https://ideas.repec.org/a/aen/journl/2011v32-01-a06.html) | European nuclear: about 0.5% output lost per °C from efficiency, and more than 2%/°C in heat waves and droughts. | Europe only. |
| [Ahmad 2021, *Nature Energy*](https://link.springer.com/article/10.1038/s41560-021-00849-y) | Global IAEA outage events: climate-linked outages went from 0.2 to 1.5 per reactor-year (1990s → 2010s). | Counts outage events, not lost MWh. |
| [INL LWRS 2023](https://inldigitallibrary.inl.gov/sites/sti/sti/Sort_66638.pdf), [NREL](https://www.nrel.gov/docs/fy17osti/66714.pdf), [GAO-24-106326](https://www.gao.gov/assets/gao-24-106326.pdf) | Incident catalogs and qualitative risk work. Once-through plants in the southern Midwest and Southeast are the most exposed. | Qualitative, or case by case. |
| [NRC scram dataset + dashboard](https://www.nrc.gov/facilities-safety/operating-reactors/reactor-safety-information-topics/operating-reactor-scram-trending) | The NRC's own scram counts since 2011. | Already done, so **do not rebuild a scram tracker.** Use it as a cross-check. |

On FFD, we found nothing beyond the NRC's aggregate annual FFD summaries and a
[2017 UCS post](https://blog.ucs.org/dlochbaum/marijuana-and-nuclear-power-plants/). A breakdown by state
against legalization dates looks new.

## Decisions (settled 2026-11-11)

1. **Name: `downpower`.** It is the industry's word for a power reduction and covers every cause.
   - `cherenkov` was rejected because it doesn't relate to the thing being analyzed.
   - `baseload` was rejected as unsearchable.
   - `derate`, `coastdown` and `heatsink` were rejected because each names a single cause.
2. **Audience: a public site on Fly from week 1.** It stays effectively private until an announcement.
   Every chart state is permalinkable from the start.
3. **Model: two fact tables on a shared plant, unit and state spine.**
   - `unit_day` holds power %, lost MWh and the classified cause.
   - `event` holds every Event Notification.
   - FFD lives in `event`, not in the loss ledger, because a positive test almost never costs output.
   - Scrams appear in both tables, which gives a free cross-check between the two NRC sources.
4. **All Rust, statistics included.** Revisit only if the paper conversation happens. Staggered
   difference-in-differences for legalization is where hand-rolled estimators get attacked;
   [Callaway & Sant'Anna](https://bcallaway11.github.io/did/) is the reference implementation, and plain
   TWFE is biased under staggered adoption.
5. **Explorer first, plus a findings layer.** Each finding is a saved, permalinked chart state with a
   note. The findings become the outline for the post or paper.
6. **Look: the instrument design language without the grid background.** That keeps it from reading like
   a work tool. The body no longer carries `.grid-bg`.
7. **Freshness: one idempotent, incremental pipeline (raw cache → parse → normalize)** serves both the
   backfill and the daily update. The daily update runs as a background task inside the server binary.
   Every raw page is kept, because the NRC has moved URL schemes before (`reading-rm/...` →
   `documents-reports/...`).
8. **Repo: public, at `github.com/twitchax/downpower`.**
9. **Store: SurrealDB 4, embedded (`kv-surrealkv`) on the Fly volume.** `DOWNPOWER_DATA_DIR` points at
   it, and the default is `./data`.

## Decisions (settled 2026-11-12)

Grilling rounds 2 and 3. The facts behind them, including the Wayback coverage counts, are in
`docs/research/data-sources.md`.

### Sources and access

Decisions 10, 12 and 13 were revised later on 2026-11-12, after the nrc.gov 403 lifted
(`data-sources.md`, "The access problem"). The Wayback plan they replaced survives as the fallback.

10. **Pages come from nrc.gov directly.** Every status page from 1999 on, and every Event
    Notification page, is fetched once into the raw store (Decision 15).
    - Politeness: one request every 5 seconds under `downpower/0.1 (+https://github.com/twitchax/downpower)`,
      the User-Agent the NRC email names, with backoff on 429s and 5xx responses.
    - A page is settled once it has been fetched 28 days or more past its date: a status page's
      reason column fills in then, and an EN page's events are still being edited (Decision 29).
      The fetcher resumes by skipping settled pages.
    - **A 403 stops the run,** which shows as a failed run on `/status` (nothing pages anyone). If the block returns, the fallback is the original plan: for
      each report date, the newest Wayback capture taken 28 or more days after it.
    - About 10,200 status pages (roughly 14 hours) and 7,000 EN pages (roughly 10 hours), run once
      from the home box.
    - The raw NRC page stays the record; no third-party copy is taken outright.
11. **Numbers come from EIA's keyless bulk `NUC_STATUS.zip`.** It covers 2007 onward, about a day
    behind, and supplies capacity and the days the NRC pages miss.
    - It needs no API key; the v2 API does, even for metadata.
    - Where an NRC page and EIA both exist, the NRC page wins.
    - EIA's percent outage is 100 minus the NRC power value, so their disagreement rate (shown on
      `/status`) mostly catches crosswalk mistakes. Across 2007–2026 they disagree on 12 of 714,972
      unit-days.
    - The raw store keeps the NDJSON file inside the zip, about 6 MB as a blob.
12. **Recent reason text comes from re-fetching.** The daily job fetches the newest status page
    (numbers only) and the page that has just passed its 28-day hold (reasons). Until a day passes
    the hold, its readout says "reason not yet published".
    - The job runs at start and every six hours (revised 2026-11-14). Each run fetches status and
      Event Notification pages alike: unsettled pages up to 60 days past the hold, any day in the
      hold with no report yet (nothing stored, a 404, or a status page reading "No data
      available") until one appears, and the newest pages (yesterday's and today's status pages,
      the last week of EN pages). It fetches `NUC_STATUS` once the stored copy is a week old.
      PRD-0003 adds the weekly scram dataset (Decision 33).
    - It rebuilds the ledger only when the raw store's content changed, and records each run for
      `/status`. One task fetches and rebuilds, so two rebuilds never overlap.
13. **The NRC email.** Aaron sent it to the Chief Data Officer on 2026-11-12.
    - It asks what the Power column measures (see "Still open") and whether a bulk export of both
      series exists.
    - It tells the NRC that, absent an export, downpower reads the archive once at the rate and
      User-Agent in Decision 10.
    - Its first draft asked for an allowlist. That ask was dropped when the 403 lifted.
    - Rejected while the block stood: Wayback's Save Page Now used as a proxy, which just routes our
      requests around the block, and data from third-party scrapers that fake a browser fingerprint.
14. **The `mike-welch/NRC_Power_Reactor_Status_Reports` CSVs (1999–2016) are a checker, not a
    source.** We compare our parse against them once and record the agreement rate in the docs. The
    CSVs are not vendored: their repo has no license file.

### Storage

15. **Raw pages are the system of record.** Each fetched page is stored zstd-compressed and named by
    its sha256, plus an append-only manifest (source, URL, capture time, fetch time, hash).
    - Surreal holds everything derived, analysis outputs included.
    - A `derived_version` stamp triggers a background rebuild from raw whenever the parser or the tag
      table changes. Each build is its own table, and the previous one keeps serving until the new
      one is complete (revised 2026-11-14), even when the deploy changed the shape of the build
      record that names it (2026-11-15).
    - New raw content under the same `derived_version` updates the current table in place (revised
      2026-11-15): the ledger is built again, but only the unit-months whose rows hash differently
      are rewritten, so a day's new pages cost seconds of writes rather than a million rows. An
      update is checked against a full rebuild of the same raw store in the tests.
    - The backfill runs on the home box. The raw files ship to the volume, and the database is
      rebuilt there by the deployed code.
    - Backup: Fly's daily volume snapshots plus the home-box copy.
16. **The unit key is the NRC docket number** (for example, `05000275` is Diablo Canyon 1).
    - A committed crosswalk CSV maps each docket to every NRC name variant, the EIA plant and
      generator, a display name, its state, and the retirement date.
    - It covers units retired since 1999.
    - A unit is in service from commercial operation (Watts Bar 2, Vogtle 3 and 4 started after
      1999), and out of service between a shutdown and a restart, such as Browns Ferry 1 from 1985
      to 2007. The pages list a unit in startup testing or a defueled unit at low power, and
      neither is lost output (revised 2026-11-14).
    - A name the crosswalk doesn't know fails the backfill.

### Classification

17. **Causes come in two levels: fine causes grouped into 8 families.** The families are the
    barcode's colors.

    | Family | Includes |
    |---|---|
    | Refueling | refueling outages |
    | Fuel cycle | coastdown, rod pattern adjustment |
    | Forced | scrams, forced outages, trips |
    | Maintenance | planned maintenance |
    | Equipment limitation | steam generator, transformer, condenser, recirculation pump |
    | Environmental | heat, water, marine life, weather |
    | Grid | MWe/MVAR limits, dispatch |
    | Unattributed | unknown tags, unresolved EN references, everything else |

    `Main Condenser Inefficiencies` sits under Equipment, but its fine cause keeps it addressable for
    the heat analysis.
18. **Each tag-table entry has a kind.**
    - `cause` attributes lost output.
    - `flag` is context only: grid and weather alerts, conservative ops. Flags are stored as a set on
      `unit_day`. In the July 2025 sample they mostly sit on full-power rows; for example, Hot Weather
      Alert is on 38 of 43.
    - `transition` covers Increasing Power, Startup in Progress, Holding Power and Defueled. A
      transition continues the unit's last attributed cause when that day is at most 14 days back,
      and is Unattributed otherwise (revised 2026-11-14). Inherited days count as attributed, so a
      run of transitions (weeks of "DEFUELED" after one refueling tag) carries the cause through,
      and the evidence names the day the cause was observed. A newly observed cause restarts the
      chain, and a day without a cause neither extends nor breaks it.
    - `xref` covers `See EN# N`, which resolves through the event it cites (Decision 32), and is
      Unattributed with its number and the reason when it doesn't resolve.
    - Matching (revised 2026-11-13): normalize (lowercase, collapse whitespace), split the reason
      into tags on `;` and line breaks, and look up each tag's exact key. A tag no key matches goes
      through an ordered list of keyword rules, each a committed regex mapped to one entry, and the
      first rule that matches wins. The observed layer records which key or rule matched. There is
      still no fuzzy matching (no edit distance, no embeddings).
    - Rules, because exact keys can't cover the archive: it holds 21,864 distinct tags, 12,212 of
      them used once, and before about 2019 the column is free text. The top 1,000 keys cover 81%
      of tag uses, and eleven rough keyword rules already cover 87%.
19. **A precedence order picks the primary cause on multi-cause days:** Forced > Refueling >
    Maintenance > Equipment > Environmental > Grid > Fuel cycle > Unattributed.
    - Every cause stays on the row, so views can count "any mention".
    - Splitting the loss between causes would imply a precision the text doesn't have.
    - The heat analysis drops any day that carries a fuel-cycle tag.
20. **Every label is either observed or attributed.**
    - *Observed:* the tags as written and the causes the table maps them to. It's deterministic and
      checkable against the source text.
    - *Attributed:* everything inferred, meaning the primary cause (Decision 19), transition
      inheritance, resolved EN references, and the heat-versus-marine split of "Environmental
      Conditions". Each attributed value records the method that produced it (for example
      `precedence_v1`, `inherit_14d`) and its evidence.
    - "Environmental Conditions" is observed as `environmental_unspecified` and is never heat by
      default.
    - Charts default to the attributed layer and can be switched to observed only.
21. **Unknown tags fail at three levels** (revised 2026-11-13). A tag is *known* when a key or rule
    matches it, or when the committed `catalog/unclassified.tsv` lists it, which accepts it on
    purpose as Unattributed.
    - A CI test checks that every distinct tag in the committed `catalog/reasons.tsv` snapshot of
      the archive is known. `cargo xtask reasons` regenerates the snapshot from the raw store.
    - The backfill and an operator's rebuild fail hard on a tag that isn't known.
    - The daily ingest and the server's own background rebuild store the row as `unknown_tag`
      (counted as Unattributed) and list it on `/status`, so one new tag can't freeze the site
      (revised 2026-11-14: the server's rebuild runs unattended after a deploy).
    - An LLM only proposes new table entries, offline.
22. **Lost output = (100 − power) % × net capacity × 24 h, labeled "reported power reduction".**
    - Capacity comes from `NUC_STATUS` from 2007 on, and from EIA-860 net summer capacity before
      that (`catalog/capacity.csv`). A zero `NUC_STATUS` rating isn't one: EIA zeroes a retiring
      unit's capacity weeks before it stops.
    - "100% electrical capability" and its variants become their own cause,
      `full_electrical_output`, which books no lost output (`no_lost_output` in `catalog/tags.toml`,
      revised 2026-11-14). A unit at full electrical output reading 97–99% thermal has lost no
      energy against its net capacity. Turbine, administrative and uprate limits still count.
    - The heat efficiency loss ("the slope") probably never appears in the NRC column (see "Still
      open"). It is measured separately, as the monthly gap between actual EIA-923 generation and
      the generation implied by reported power: the full-power shortfall (Decision 54).

### Views

23. **Charts are hand-rolled.**
    - SVG views keep their geometry in a pure, unit-tested module, and the view only places it.
    - The barcode is the one canvas view. It draws from a packed buffer with one byte per cell (3
      bits family, 5 bits power bucket), about 1.1 MB before gzip, served by a dedicated ETag-cached
      endpoint.
    - Chart state lives in the URL query, parsed into one typed struct per view.
    - Load the `dataviz` skill before building the first chart.
    - Built (PRD-0002 T-013 to T-015): the buffer format is `downpower_core::barcode`, and a rebuild
      packs it and the monthly series (`downpower_core::series`) per layer beside the rows, so no
      view ever reads them. The design language's chart tokens stop at three series, so the eight
      family colors are the dataviz skill's reference hues in `style/_families.scss`, ordered so
      every neighbor in `Family::STACK` passes its validator on `--bg-0` and `--bg-1`, with
      Unattributed a cool gray. Every view shares one `ViewState` (`?from&to&layer&families`).
24. **The hero view is the fleet barcode,** with the stacked area of lost MWh by cause beneath it as
    its summary. Both share one filter state. It may be revisited.
25. **Findings are markdown files in git, `findings/NNNN-slug.md`** (revised 2026-11-26 by
    Decisions 44 and 46).
    - The frontmatter holds the view and its URL state, and the body holds the note.
    - They live in git because they can't be rebuilt from raw, deserve review, and can be checked
      in CI: a test asserts every finding's state still parses. They are compiled into the app
      (Decision 44), not loaded into Surreal.
    - `cargo xtask finding` writes a stub (Decision 46), not a dev-only button.
26. **Sequence** (revised 2026-11-16 and 2026-12-11).
    - **PRD-0002:** the status-report ledger as a deployed vertical slice.
    - **PRD-0003:** Event Notifications ingest: every category parsed, the 28-day hold, `See EN#`
      resolution and both scram cross-checks (Decisions 28–33).
    - **PRD-0004:** the events explorer and the barcode's event markers (Decisions 34 and 35).
    - **PRD-0005:** fitness for duty and the legalization overlay (Decisions 36–38). Every break
      behind its series is in `docs/BREAKS.md`.
    - **PRD-0006:** fleet trends from the ledger alone (added 2026-11-18): loss as a share of net
      capacity by year and month of the year, refueling outage length, and scrams per 100
      operating unit-years.
    - **Then the joins, in order:** EIA-860 cooling type and water body (PRD-0009, Decisions 48–51),
      then EIA-923 generation and Schedule 8D's cooling-water temperatures (PRD-0010, Decisions
      52–56), then NOAA hourly weather (wet-bulb), then USGS intake temperature, then EIA-930.
27. **Domain: `downpower.twitchax.com`.** DNS is on Cloudflare. A domain of its own only if the
    announcement earns one. Live 2026-11-14: DNS-only A and AAAA records for the app's shared IPv4
    and dedicated IPv6, so Fly terminates TLS with its own Let's Encrypt certificate.

## Decisions (settled 2026-11-16)

Grilling round 4, on Event Notifications. The facts behind them (the stored archive's categories,
identity fields, update markers and FFD counts) are in `docs/research/data-sources.md`.

### Event Notifications

28. **Every category is parsed, and every category gets views.**
    - That is all 19,725 events in the store, not only Power Reactor: Agreement State,
      Non-Agreement State, Hospital, Fuel Cycle Facility, Part 21, Research and Non-Power
      Reactor, ISFSI, Transportation, Other Nuclear Material, and General Information (or Other).
    - Category labels are kept as published. The explorer groups the two renamed pairs.
    - One `event` row per event number, with a row per unit for reactor events. An event can
      appear on several pages, and pages are rendered from the NRC's current database when
      fetched, so the copy from the most recently fetched page wins.
29. **An EN page settles 28 days after its date** (it was 2), like a status page. 22% of events
    are edited after publication: 15.5% after day 2, 6.9% after day 28. Each update-loop run also
    refetches any status date inside its hold whose stored page has no report yet, until one
    appears, so a late report doesn't wait four weeks for its reasons.
30. **Updates and retractions.**
    - The appended `* * * UPDATE … * * *` blocks parse into a timeline (date, time, from, to,
      text). An "EN Revision Imported" line is a note, not an update.
    - A retracted event stays listed and marked, but counts toward nothing: no scram, no resolved
      reference, no FFD count. Retracted means the page's own `THIS EVENT HAS BEEN RETRACTED`
      banner, the NRC's flag: retraction markers without it are mostly retractions later withdrawn,
      and "retract" in the text is as often a radiography source (PRD-0003.log.md#t-002).
    - The NRC's past versions of a page aren't reconstructed: the appended updates already carry
      the history, and the backfill fetched each page once.
31. **Facility identity.**
    - Reactor events map to dockets through the unit catalog's names (Decision 16) and a new
      `catalog/facilities.csv`. It covers reactors outside the ledger (shut down before 1999, or
      under construction), fuel cycle facilities with their ownership history, and research and
      non-power reactors, all keyed by docket.
    - A fuel cycle name matches with its state, since `GENERAL ELECTRIC CO.` is two GE facilities,
      and a non-power reactor on its license number, since its printed docket is once a digit
      short (PRD-0003.log.md#t-004).
    - An unknown facility name fails the backfill and is quarantined at runtime (Decision 21).
    - Materials licensees group by (state, license number), shown under the newest name.
    - Part 21 vendors stay text.
32. **A `See EN# N` resolves through a rule table** over the event's scram code and 10 CFR
    sections, method `xref_en_v1`.
    - A scram code other than `N` gives `scram`, a required shutdown gives its own fine cause, and
      anything the table doesn't match falls back to Forced/`en_reported`.
    - The evidence names the event and the deciding field. The resolved cause competes in
      Decision 19's precedence like any other, and loses a tie to a cause the reason names, which
      is observed rather than inferred (revised 2026-11-17).
    - A required shutdown matches on its 10 CFR description as well as its code: the 2000
      revision of 10 CFR 50.72 moved it to (b)(2)(i), which had meant a degraded or unanalyzed
      condition, and both meanings appear in 2001 (PRD-0003.log.md#t-005).
    - `RPS ACTUATION - CRITICAL` is not a rule: sections belong to the whole event, and on a
      multi-unit event it names only the unit that scrammed. The unit's own SCRAM Code decides.
    - Unresolved references carried 58 TWh, 2.4% of all lost output and half of Unattributed.
      Resolution attributed 42.6 TWh and left 18.6, of which 16.4 cited events the archive
      lacked; with the weekend Event Notification pages (Decision 10) it attributes 60.3 TWh and
      leaves 2.7 (revised 2026-11-17).
33. **Scrams are checked twice, never rebuilt into a tracker.**
    - **Internally:** each EN scram against the status reports' drop on that unit, and each
      status-report scram outage against an EN, matched within 2 days or by a citation anywhere
      in the reason. Over the archive the reports show 99.7% of EN scrams, and an EN reports
      97.5% of report scrams (PRD-0003.log.md#t-007, revised 2026-11-17).
    - A `scram` tag names a reactor trip. Tripped pumps, lines and breakers, tests of a trip
      system and work on its parts take their own causes, which the check found the scram rule
      catching. A turbine or generator trip naming no reactor trip is `turbine_generator`, or the
      cause the tag names: a turbine trip scrams the reactor only above a power interlock, and the
      event's SCRAM Code says whether it did. A tag whose unit's event reports a scram is a key
      (revised 2026-11-17).
    - **Against the NRC's scram dataset** (`scram-event-notifications.xlsx`, CC0): stored in the
      raw store, rechecked weekly, and reconciled by event number and docket over its span (2011
      to 2025-05-12). Known differences: a retraction on either side, and a scram of ours from a
      reactor not critical that the dataset lacks, since it counts scrams of a critical reactor
      (701 of its 708 matches). 97.7% agree (revised 2026-11-18).
    - Both agreement rates go on `/status`, with the detail from a `cargo xtask` command.
    - Rejected: the NRC's IE01 performance-indicator rates. They are a rate per 7,000 critical
      hours, last updated 2023.
34. **The events explorer.**
    - `/events` lists events newest first. Its filters live in the URL: date range, category,
      state, facility or unit, 10 CFR section, emergency class, scram, and text.
    - A chart of counts per month by category follows the same filters.
    - `/events/{number}` shows the header, the unit table, the text with its update timeline, the
      NRC link, and, for a reactor event, that unit's barcode strip around the date.
    - Search scans each event's lowercased title, text and names in memory, held per build (35 MB
      for 22,428 events). Measured against SurrealDB's full-text index, it answers as fast on one
      core (11–17 ms against 6–34 ms) at a quarter of the memory, costs no write on a rebuild, and
      matches substrings, where the index misses "scrammed" for `scram` (PRD-0004.log.md#t-001,
      revised 2026-11-18).
35. **Event markers on the barcode are off by default.** They are turned on from the legend and
    kept in the URL. A scram has its own shape (shape before color), hovering shows the number
    and title, and clicking opens `/events/{number}`.

### Fitness for duty

36. **An FFD event is one coded 10 CFR 26.73, 26.719 or 26.417(b)(1),** plus a reviewed list of
    exceptions in `catalog/`, never matched on the title or on bare keywords.
    - About 905 events: 899 by code, plus 6 from 1999–2008 coded 73.71.
    - Substance, role and kind come from ordered phrase rules with tests, as `catalog/tags.toml`
      works. Bare keywords misfire: `THC` matches typos of "the", and "positive" matches tritium.
    - The reports are a subset by rule: 26.719(b) covers substances in a protected area,
      violations by licensed operators, supervisors and FFD staff, and program failures.
      Rank-and-file positives appear only in the annual 26.717 summaries. The view says so.
37. **Legalization dates are a hand-curated `catalog/cannabis.csv`.**
    - Per state: adult use effective, licensed sales since, and medical use effective.
    - Built from Wikipedia's timeline (CC BY-SA, so the file carries an attribution notice) and
      cross-checked against NCSL's years.
    - "Medical" counts comprehensive programs only, each checked against its statute.
38. **The overlay is national, not state by state.**
    - Only 6 events name marijuana, and a state sees 1–3 drug-related events a year, so a state's
      before and after can't separate an effect from noise.
    - The view shows drug-related FFD events per 100 operating unit-years beside the share of
      operating units in adult-use states, as two charts on one time axis. The 2008 rule change
      is marked.
    - State detail is a table. Construction sites (Vogtle 3 and 4 before commercial operation)
      are counted apart so they don't inflate the operating rate.
    - The staggered difference-in-differences of Decision 4 is not part of it.
39. **No email channel.** The GovDelivery list was never subscribed, and the event pages carry
    everything it would. The `nrc@twitchax.com` route was deleted on 2026-11-16.

## Decisions (settled 2026-11-23)

Scram triggers (PRD-0007), from a scratch read of the 1,802 scram Event Notifications
(`.prds/PRD-0007.log.md`).

### Scram triggers

40. **Every scram EN gets two tags: a system and a circumstance.**
    - The system is what the text says started the scram, the most upstream cause it names; the
      circumstance is weather, testing, maintenance, an operator or technician error, or none.
    - One ordered list would have to choose between "feedwater" and "testing" for a feedwater trip
      during a test, and the decline in scrams during testing and maintenance is a circumstance.
    - Ordered phrase rules plus a reviewed list, as the FFD tags work (Decision 36), scored
      against a sample labeled by hand before any rule existed.
41. **Seven systems and `not_named`.** Feedwater, turbine and generator, plant electrical, offsite
    power, cooling water, reactor and coolant system, and instruments. Fire, main steam isolation
    and control rods fold into them, since a chart carries at most eight colors.
    - A text naming only the protective signal takes the signal's system: a turbine trip is turbine
      and generator, a low steam generator level is feedwater. So the system is what tripped as
      filed, not the root cause, which 40% of scram ENs leave under investigation.
    - `not_named` is the rest, 4 of the 150 labeled events, and every view shows it (revised
      2026-11-23, from the labeling guide in `crates/downpower-ingest/tests/fixtures/scrams`).
42. **A scram's cost is its episode.**
    - The unit's days from the drop until it is back within 10 points of the power it scrammed
      from, whatever cause the ledger attributes each day to: repair days after a scram usually
      name the repair, so the `scram` cause alone undercounts.
    - A Refueling day or the unit's next scram ends it early, so a scram just before an outage
      doesn't book the outage.
    - The energy is measured below the pre-scram power, not below 100%. Episodes sit beside the
      attribution and change no day's cause.
43. **A `/scrams` page,** sharing the trends' range: scrams per 100 unit-years by system, lost
    output by system, the circumstances, and a unit table, where design differences (the BWR/6
    units) show. The trends page's scram chart links to it, and the explorer gains `trigger=`.

## Decisions (settled 2026-11-26)

Findings (PRD-0008). Two of them revise Decision 25.

### Findings

44. **Findings are compiled into the app, not loaded into Surreal.**
    - `downpower_core::findings` parses each file and renders its note to HTML at build time, in
      the app's build script, so the server and the wasm share one table of findings.
    - The server renders a finding's note, title and link-preview tags with no fetch, an edit to
      a note costs no ledger rebuild (12 minutes on Fly), and the wasm carries HTML rather than a
      markdown parser.
45. **A finding's page shows its figure live** at the pinned state, with a link that opens the
    whole view there. Each view lists the findings drawn on it, and the nav gains `findings`.
46. **`cargo xtask finding <url> <slug>` writes a finding's stub,** with its query canonicalized and
    its dates from the local build, in place of the dev-only save button. Either author can use it,
    and the server never has a route that writes files.
47. **Notes are in Aaron's voice, and each lands only after he has read it.** The pages around them
    stay neutral. A finding shows the day it was written and the data's last day then, because its
    numbers hold as of that day.

## Decisions (settled 2026-12-09)

The first of Decision 26's joins (PRD-0009), from a read of EIA-860's cooling tables and of the
live ledger (`.prds/PRD-0009.log.md`).

### Cooling and the environment page

48. **Each unit's cooling is one reviewed row in `catalog/cooling.csv`,** written by `cargo xtask
    cooling <dir>` from a directory of EIA-860 zips, as `capacity` works (Decision 22).
    - EIA-860 has no generator-to-cooling link. A generator links to a stand-in boiler (`NSS1`)
      and the boiler to a cooling ID, through `6_1_EnviroAssoc`'s `Boiler Generator` and `Boiler
      Cooling` sheets. The systems are on `6_2_EnviroEquip`'s `Cooling` sheet. Several units can
      share one system (Browns Ferry's `SITE`), and a unit can link to two (Robinson 2).
    - The cooling table lists no nuclear plant before 2010, and the types barely change after it:
      most changes are recodes (`OF`/`OS` became `ON` by 2012, `RF` became `RI` by 2016). So a unit
      gets one row, from the newest file that links it, and it stands for every year. The review
      decides the few changes that may be real (Comanche Peak's `ON` to `RC` in 2016, Clinton's
      helper tower in 2020) and notes them in the row.
    - The xtask reads the 2012, 2016, 2020 and 2025 files, which between them link every unit,
      retired ones included, in the 2012 layout and the one used from 2016 on. A re-run keeps each
      row's reviewed columns. The zips are not committed.
    - A unit in `catalog/units.csv` without a row fails the tests.
49. **Five cooling groups, by where the heat goes:** once-through to the sea or an estuary,
    once-through to a river or lake, once-through with helper towers, a pond, lake or canal (`RC`),
    and cooling towers. One tested function derives the group from the row's EIA codes and water
    type.
    - Each split shows in the ledger. Environmental losses from 1999 to 2025,
      in full-unit-day equivalents per 1,000 unit-days, from the live barcode's power buckets:
      0.70 at sea and estuary plants, 0.25 at river and lake ones, 0.62 with helper towers (96% of
      it from June to September), 0.83 at ponds (mostly Turkey Point's canals), and 0.18 at
      towers.
    - EIA's own codes are kept in the row and shown in the unit table.
50. **The water body is a cleaned name, reviewed by hand, plus EIA's water type** (fresh, saline,
    brackish, reclaimed). EIA's `Cooling Water Source` is free text: 56 strings across the nuclear
    plants' 100 cooling IDs, misspelled (`LAKE MICHEGAN`) and renamed between years (Peach Bottom's
    `Susquehanna River` became `Conowingo Pond`). The water type gets the same review: Salem 1 and
    2 share the Delaware estuary, but EIA's 2025 file calls one brackish and the other fresh.
51. **An `/environment` page compares environmental losses across the cooling groups.**
    - It counts the Environmental family's four causes (heat, weather, marine life,
      unspecified) and, off by default, `main_condenser_inefficiencies`, the Equipment cause
      Decision 17 kept apart for this. Each day counts under its cause in the layer, as on every
      other view.
    - Color is the cooling group throughout. The causes are a filter row (`?causes=`). It shows each
      group's loss as a share of its net capacity by month of the year and by year, one line per
      group, and a unit table: group, EIA's codes, water body, water type, and lost output per cause.
    - It takes `?from&to&layer` like the other views, and the rebuild computes its series beside
      theirs. The nav gains `environment` after `scrams`.
    - Its intro says what it counts, and that the heat efficiency loss doesn't show in the NRC's
      column (Decision 22).
    - Cooling shows nowhere else until a finding needs it.
    - One finding ships with it, measured on production after the deploy (Decision 47).

## Decisions (settled 2026-12-11)

Scoped with Aaron for PRD-0010, from a read of EIA-923's files for 2003, 2008 to 2011, 2013 and
2024.

### Generation and cooling water

52. **EIA-923 generation comes before the weather join** (revising Decision 26's order). It measures
    the heat efficiency loss the NRC column can't see, from one source, and it settles whether the
    column is thermal (see "Still open"): if full-power summer months produce less than full-power
    winter ones, it is.
53. **EIA's own annual zips are the source, from 2003.**
    - Page 1's nuclear rows carry a unit ID from 2003, and each (plant, unit ID) pair equals a
      (`eia_plant`, `eia_generator`) pair in `catalog/units.csv` for all 107 units. 2001 and 2002
      count only if they carry one too.
    - The zips go into the raw store like `NUC_STATUS` (Decision 15), every body kept: about 350 MB
      for 2003–2024 and a new body about monthly. If the volume runs short, old bodies get pruned, or
      the extracted rows are kept with the source cited and the zips deleted.
    - PUDL's cleaned per-unit file is a one-off cross-check in the PRD's log, never a source, as
      Decision 14 treats the mike-welch CSVs.
    - The backfill runs once. After it, each fetching run fetches the current and previous year's
      files when the newest is 7 or more days old. A year's URL moves from `xls/` to `archive/xls/`
      when EIA archives it, and EIA re-issues archived years at the same URL, so re-fetching one is
      `downpower fetch --series eia923` by hand.
54. **The full-power shortfall.**
    - A full-power month is one in which every day reads 100% or full electrical output.
    - Its shortfall is the unit's output below its own winter rate: the mean MWh per hour over the
      full-power December, January and February months of the same fuel cycle. Cycles run between
      refueling outages, so an uprate never straddles a baseline. A cycle with no full-power winter
      month is excluded, and the page counts the exclusions.
    - A full-power month whose EIA generation is under half, or over one and a half times, the
      unit's capacity energy (net capacity × hours) is a disagreement between the two sources: it is
      excluded, counted, and left out of every winter rate, since one bad December would skew a
      whole cycle (D.C. Cook 2 files 0 GWh for a full-power December 2015).
    - It is shown as a share of winter output and in GWh, and it never adds to reported power
      reduction (Decision 22).
55. **Schedule 8D's monthly cooling-water temperatures, from 2010.** Intake and discharge, average
    and maximum, in °F; 2008 and 2009 report one annual peak per season and are left out, as are
    flows and chlorine. A unit's cooling system joins by the catalog's cooling ID, then the plant's
    `PLANT` row, then a reviewed `eia923_cooling_id` in `catalog/cooling.csv` (Seabrook files `1`
    against EIA-860's `001`, and Vogtle `1-2` and `3-4` from 2025). `cargo xtask schedule-8d`
    prints, per year, the units that join nothing and those whose systems leave the temperatures
    blank.
56. **`/environment` gains the shortfall:** by month of the year, one line per cooling group; against
    intake temperature, one dot per unit-month from 2010, in a panel per cooling group on shared axes
    (five groups overrun a scatter's three-category limit, and the dots past the y axis sit on its
    edge as squares, counted); and two columns in the unit table, GWh and the share of winter
    output. The range applies to both figures; the layer and the cause filter don't.

## Still open

- **What the Power column measures: thermal, by the generation data; the NRC hasn't confirmed.**
  Its Data Dictionary says only "Power Reactor Operating Capacity for that date (between 0 and 100
  percent)", and the NRC hasn't replied (Decision 13). PRD-0010's full-power shortfall (Decision
  54) answers it from EIA-923: a unit at 100% every day of July makes 1.7% (sea) to 4.0% (helper
  towers) less per hour than in its own fuel cycle's winter, from 2003 to 2026. At 100% of rated
  electrical capability the two would match, so 100% is rated *thermal* power, and the earlier
  evidence agrees: a 99% unit annotated "100% ELECTRICAL CAPABILITY", and `Limited to … 1250 MWe`
  grid caps appearing below 100%. Decision 22 doesn't depend on the answer; the "slope versus
  cliff" analysis can now take the column as thermal. It leaves this list when the NRC confirms.
- **A causal FFD analysis** (the staggered difference-in-differences estimator of Decision 4).
  PRD-0005's overlay is descriptive (Decision 38). Whether the data can support more waits on
  what that view shows.

## Deploy

- `fly.toml` is at the root.
  - App `twitchax-downpower` (created 2026-11-12), region `sjc`. Fly deprecated `sea`, and it refuses
    new resources there.
  - Always on (`min_machines_running = 1`, no auto-stop), so the ingest task never skips a day.
  - Health check on `/healthz`.
- **Gotcha: volume ownership.** Fly mounts volumes root-owned, and `fly ssh` writes files as root, but
  the server runs as uid 10001. `docker/entrypoint.sh` starts as root, chowns whatever under `/data`
  isn't 10001's, and drops to 10001 with `setpriv` (util-linux, in `debian:stable-slim`).
  `docker/smoke.sh` checks it over a root-owned Docker volume, in CI and as `cargo make docker-smoke`.
- **One machine.** Two would mean two volumes and two update loops fetching from nrc.gov. Fly gives
  a process group with a mounted volume one machine on its first deploy (`--ha` adds spares only
  to groups without volumes), and later deploys keep the count; `fly scale count 1` pins it.
  fly.toml has no count of its own.
- **Gotcha: Fly's remote builder can die mid-build.** On 2026-12-10 it went silent compiling
  SurrealDB and dropped after an hour, releasing nothing. CI's Docker job pushes every main commit,
  smoke-tested, to the public `ghcr.io/twitchax/downpower:sha-<sha>`, so `fly deploy --image
  ghcr.io/twitchax/downpower:sha-<sha>` deploys the same build without one (PRD-0009.log.md).
- **Gotcha: SurrealKV sizes its memory from the host.**
  - With the defaults, the smoke run on a 256 GB box logged a 4 GiB max memtable and a ~122 GiB block
    cache. On the 1 GB Fly VM that is an OOM waiting for the first bulk ingest.
  - Both are capped at 64 MiB in `db::open` through `surrealdb::opt::Config::datastore_option`
    (`surrealkv_max_memtable_size`, `surrealkv_block_cache_capacity`). Measured in T-008: a full
    rebuild peaks at 292 MB on two CPUs (PRD-0002.log.md).
- **Sizing (PRD-0002):** a 1 GB `shared-cpu-1x` VM and a 5 GB volume. The raw store is 268 MB for
  both NRC series (2.3 GB uncompressed), each `NUC_STATUS` copy adds about 6 MB, and a ledger
  build takes 282 MB, two of them while a rebuild swaps. Ten back-to-back rebuilds left the
  database between 532 and 782 MB, as compaction reclaims each dropped table.
- **Rebuild cost on the shared vCPU.** Fly throttles a shared vCPU to a small share of a core once its
  burst is spent, so CPU-seconds are what count. Measured pinned to one core (2026-11-15): a full
  rebuild takes 73 s (it took 104 s, and 11 to 20 minutes on Fly, before the parser stopped
  building a DOM for whole pages), and the daily in-place update takes 13 s. Peak RSS is 235 to
  360 MB. A full rebuild happens only when a deploy changes the parser or the catalog, and the old
  build serves until it lands.
- **Gotcha: a second process beside the server doesn't fit 1 GB.** After a rebuild the server holds
  about 576 MB, and on 2026-12-22 a `downpower fetch --series eia923` over `fly ssh`, parsing each
  zip to check it, got the server OOM-killed at 2009. The 2009–2024 backfill ran at 2 GB
  (`fly machine update --vm-memory 2048`), and the next deploy took fly.toml's 1 GB back.
- **EIA-923's parses are cached by zip hash for the life of the process.** Re-parsing 24 years'
  workbooks took an update from about 25 s to 343 s on Fly, so the first update after a start
  parses them and later ones parse only a re-issued year (PRD-0010.log.md, T-006).
- **Outward steps, each needing Aaron's go-ahead:**
  - `gh repo create`, approved 2026-11-12. The auto-mode classifier refuses it even after approval,
    so Aaron runs it himself.
  - `fly volumes create`, approved and done 2026-11-14.
  - DNS, approved and done 2026-11-14.
  - `CODECOV_TOKEN`, once there is real code to cover

## Analysis notes, for later

- **Heat.**
  - The right predictor depends on cooling type: wet-bulb for tower plants, intake water temperature for
    once-through plants. Coffel & Mankin used dry-bulb air temperature everywhere.
  - A segmented regression per unit separates the *slope* (condenser backpressure, a smooth efficiency
    loss) from the *cliff* (NPDES discharge limits, ultimate-heat-sink tech-spec limits).
  - If the Power column is thermal (see "Still open"), the slope is invisible in the NRC data: the
    reactor stays at 100% while MWe drops. Only the cliff shows up there, so the slope has to come
    from generation data (EIA-923 monthly, EIA-930 hourly). Coffel & Mankin's EIA series has the same
    blind spot.
  - The early-morning snapshot (4–8am ET) undercounts afternoon derates. EIA-923 monthly energy, and
    possibly EIA-930 hourly nuclear output by balancing area, can measure that bias.
- **Coastdowns.** End-of-cycle reactivity declines before a refueling outage. Label them, then exclude
  them from heat.
- **Grid.** The reason text flags grid emergencies ("Maximum Generation Alert"). Measure how much
  capacity is lost *during* those alerts, which bears on how capacity markets credit nuclear.
- **FFD.**
  - Only the 10 CFR 26.719 events that must be reported within 24 hours reach the Event Notifications,
    so this is a subset of positive tests.
  - The 2008 Part 26 rewrite is a break in the series.
  - Pending marijuana rescheduling to Schedule III would change the regime again.
  - Keep a `BREAKS.md`: every definitional or reporting discontinuity, with its citation, before any
    trend line goes up.
