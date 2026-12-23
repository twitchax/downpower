# findings Specification

## Purpose
Short notes in `findings/`, each arguing one thing a chart's figure shows, compiled into the app: the file format and the checks that keep each note's view, state and figure in existence, the figure ids a note names, and the pages that show the notes beside their figures.

## Requirements
### Requirement: The finding file
A finding SHALL be `findings/NNNN-slug.md` (four digits from 0001, then lowercase words joined by single hyphens): TOML frontmatter between two `+++` lines with `title`, `summary`, `view`, an optional `query`, `figure`, `written` and `through`, then a CommonMark note with tables, footnotes and strikethrough, rendered to HTML at build time. `findings/README.md` is not a finding. (PRD-0008 T-001)

#### Scenario: A finding parses
- **WHEN** `findings/0001-a.md` sets every field, with `view = "/trends"` and `query = "?to=2025-12-31"`, over a one-paragraph note
- **THEN** the app compiles it in as finding 0001 at `/findings/0001-a`, its note as HTML

### Requirement: A bad finding fails the build
The app SHALL fail to build, naming the file, when a name breaks the pattern; a field is missing or unknown; `written` or `through` isn't a plain date, or `through` is after `written`; the title (past 100 characters) or summary (past 200) is too long, empty or spans lines; `view` doesn't start with `/` or `query` with `?`; `figure` is empty; the note is empty or holds raw HTML or a level-one heading; or two share a number. (PRD-0008 T-001)

#### Scenario: Raw HTML
- **WHEN** a note holds `<div>`
- **THEN** the build fails on `findings/<name>`, saying to write it in markdown

#### Scenario: A shared number
- **WHEN** `0001-a.md` and `0001-b.md` both exist
- **THEN** the build fails naming both and the number `0001`

### Requirement: The catalog check
The test suite SHALL fail, naming the finding, when its `view` isn't `/`, `/trends`, `/scrams`, `/environment` or `/ffd`; its query sets a parameter the view doesn't read, or doesn't read back unchanged through the view's URL state (as `views` describes); its `figure` isn't one of the view's; or its title, summary or note still holds a `TODO`. (PRD-0008 T-001 T-004)

#### Scenario: A parameter the view doesn't read
- **WHEN** a finding on `/ffd` has `query = "?from=2010-01-01"`
- **THEN** the check fails saying `/ffd` doesn't read `from`

#### Scenario: A query out of canonical order
- **WHEN** a finding on `/trends` has `query = "?families=forced,grid"`
- **THEN** the check fails with the query it reads back as, `?families=grid,forced`

### Requirement: Figure ids
Every chart figure SHALL carry a stable id, unique on its view and in kebab case, as its HTML `id`: `/` has `barcode` and `lost`; `/trends` has `loss-by-year`, `loss-by-month`, `outage-length` and `scram-rate`; `/scrams` has `trigger-rate`, `trigger-loss` and `tied-rate`; `/environment` has `loss-by-month`, `loss-by-year`, `shortfall-by-month` and `shortfall-by-intake`; `/ffd` has `ffd-count`, `ffd-rate` and `legal-share`. (PRD-0008 T-002, PRD-0009 T-004, PRD-0010 T-005)

#### Scenario: A link to a figure
- **WHEN** a reader opens `/scrams#trigger-loss`
- **THEN** the page holds a figure with `id="trigger-loss"`, the energy chart

#### Scenario: The shortfall's figures
- **WHEN** `/environment`'s figures are listed
- **THEN** they are `loss-by-month`, `loss-by-year`, `shortfall-by-month` and `shortfall-by-intake`, in that order

### Requirement: The findings index
`/findings` SHALL list every finding newest first, each with its title linking its page, its summary, and `NNNN · written YYYY-MM-DD · on {view}`, and SHALL say `No findings yet.` when there are none. (PRD-0008 T-003)

#### Scenario: The index
- **WHEN** `downpower serve` is up
- **THEN** `/findings` carries the heading `Findings` and a link to each finding's page

### Requirement: A finding's page
`/findings/{NNNN-slug}` SHALL show the finding's number, title and `Written {written}, on data through {through}`, then its figure alone and live at the pinned state, with the cause-family key when the figure colors by family; a button opening the whole view at that state and figure, a `Table` button (the one state the page's own URL sets), and the note. An unknown one SHALL say `No finding {stem}.` (PRD-0008 T-003)

#### Scenario: A finding on /trends
- **WHEN** a reader opens a finding on `/trends`'s `loss-by-year` at `?to=2025-12-31`
- **THEN** the page draws only that figure, with the family key, and links `/trends?to=2025-12-31#loss-by-year`

#### Scenario: An unknown finding
- **WHEN** a reader opens `/findings/9999-missing`
- **THEN** the page says `No finding 9999-missing.`

### Requirement: Link previews
A finding's page SHALL carry, in the server's HTML, the title `{title} · downpower` and `description`, `og:title` and `og:description` meta tags from its title and summary, with `og:type` `article`. (PRD-0008 T-003)

#### Scenario: A shared link
- **WHEN** a client fetches a finding's page without running its script
- **THEN** the HTML's `og:title` is the finding's title and `og:description` its summary

### Requirement: Each view's findings
`/`, `/trends`, `/scrams`, `/environment` and `/ffd` SHALL each end their intro with `Findings: ` and a link to every finding drawn on them, by number, and show no such line when there are none. (PRD-0008 T-003, PRD-0009 T-005)

#### Scenario: Two on one view
- **WHEN** findings 0002 and 0003 are both on `/scrams`
- **THEN** `/scrams` links both after `Findings: `, 0002 first

### Requirement: The published findings
The site SHALL publish every finding in `findings/`; the files are the authority for each note's text and numbers, measured on the data through its `through` date. (PRD-0008 T-005)

#### Scenario: The first four
- **WHEN** the site is built from the tree as of PRD-0008
- **THEN** `/findings` lists 0001 to 0004, with 0001 on `/trends`'s `loss-by-year` at `?to=2025-12-31` and 0004 on `/ffd`'s `ffd-rate`
