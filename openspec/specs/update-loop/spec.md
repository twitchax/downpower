# update-loop Specification

## Purpose
The update loop runs inside `downpower serve`: at start and, with `DOWNPOWER_FETCH=daily`, every six hours, it fetches what the NRC and EIA have published since, refreshes the ledger, and records the run for `/status`.

## Requirements
### Requirement: When the loop runs
`downpower serve` SHALL start one update task that runs once at start. When `DOWNPOWER_FETCH` is exactly `daily` each run SHALL fetch before refreshing, and the next run SHALL start six hours after the previous one ends; with any other value or none, the task SHALL run once without fetching, only refreshing the ledger. (PRD-0002 T-011)

#### Scenario: Fetching off
- **WHEN** the task starts with no sources over a fixture raw store
- **THEN** it records exactly one run, which fetched nothing and names the build it made current
- **AND** the task ends

#### Scenario: Only `daily` turns fetching on
- **WHEN** `DOWNPOWER_FETCH` is unset, `yes`, or `daily`
- **THEN** only `daily` gives the loop sources to fetch from

### Requirement: Pages a run fetches
A fetching run SHALL fetch status, then Event Notification, pages through one fetcher paced as `raw-store` describes. For each report it SHALL fetch every unsettled page from 60 days before the hold's edge (today − 28 days) through the edge, each later date with no report yet, and the newest pages, every run: yesterday's and today's status pages, and Event Notification pages from 7 days ago on. (PRD-0002 T-011, PRD-0003 T-006)

#### Scenario: A first run over an empty store
- **WHEN** a run fetches from a fake nrc.gov into an empty store
- **THEN** it stores 89 status pages: 61 through the hold's edge, the 26 between it and yesterday, then yesterday and today
- **AND** 89 Event Notification pages: 61 through the edge, the 20 between it and 7 days ago, then the newest week

#### Scenario: A second run the same day
- **WHEN** the same day's next run fetches
- **THEN** it requests only yesterday's and today's status pages

#### Scenario: An Event Notification page captured inside the 28-day hold
- **WHEN** the store holds the page at the hold's edge captured two days after its date, the page before it captured 28 days after its date, and a page inside the hold
- **THEN** a run requests every date from 60 days before the edge through today but those two settled or stored pages
- **AND** the same day's next run requests only the newest week

### Requirement: Pages with no report yet
A date between the hold's edge and the newest pages SHALL count as having no report when the store has no capture of it, its newest capture is a 404, or it is a status page reading "No data available", and each run SHALL fetch it again until a report appears. A status page that doesn't parse SHALL count as reported. (PRD-0003 T-006)

#### Scenario: A late status report
- **WHEN** the page 10 days back reads "No data available" through two runs and then carries a report
- **THEN** each of those three runs requests it, before yesterday's and today's pages
- **AND** the run after requests only yesterday's and today's

### Requirement: NUC_STATUS a run fetches
A fetching run SHALL also fetch a fresh `NUC_STATUS`, checked as `raw-store` describes, when none is stored or the newest was fetched 7 or more days ago. (PRD-0002 T-011)

#### Scenario: NUC_STATUS once a week
- **WHEN** a second run follows a first that fetched `NUC_STATUS` the same day
- **THEN** the second run fetches no `NUC_STATUS`
- **AND** the store holds one

### Requirement: The scram dataset a run fetches
A fetching run SHALL fetch the NRC's scram dataset, checked as `raw-store` describes, after the pages and `NUC_STATUS`, when none is stored or the newest was fetched 7 or more days ago. (PRD-0003 T-008)

#### Scenario: Once a week
- **WHEN** a second run follows a first that fetched the dataset the same day
- **THEN** the second run fetches no dataset, and the store holds one

#### Scenario: The dataset is gone
- **WHEN** nrc.gov answers 404 for the dataset
- **THEN** the run records one error naming the scram dataset
- **AND** it has fetched `NUC_STATUS` and still makes a build current

### Requirement: EIA-923 a run fetches
A fetching run SHALL fetch EIA-923's previous and then current year, each checked as `raw-store` describes, after the scram dataset, when no EIA-923 record is stored or the newest was fetched 7 or more days ago, through a fetcher of its own against eia.gov at the NRC pace. (PRD-0010 T-002)

#### Scenario: Once a week
- **WHEN** a run fetches from a site that has archived the previous year
- **THEN** it requests `xls/f923_<previous>.zip`, `archive/xls/f923_<previous>.zip` and `xls/f923_<current>.zip`, counting 2 stored and 1 missing
- **AND** the same day's next run requests no EIA-923

#### Scenario: A week on, nothing new
- **WHEN** both years were stored 7 days before and EIA serves the same bytes
- **THEN** the run counts 2 unchanged and 1 missing, and every EIA-923 record names the one blob

### Requirement: A failed fetch still refreshes
A fetch error SHALL end the run's fetching, land in the run's `errors`, and leave the run to refresh the ledger from what the store holds. A refresh error SHALL land in `errors` too, and neither SHALL stop the loop. (PRD-0002 T-011)

#### Scenario: nrc.gov answers 403
- **WHEN** a run's first request draws a 403
- **THEN** the run records one error mentioning 403
- **AND** it still makes a build current from the stored pages

### Requirement: Each run refreshes the ledger
After fetching, each run SHALL refresh the ledger as `ledger` describes, so it rebuilds or updates only when the raw store's content or the binary's derived version changed and quarantines what the catalog doesn't know. One task fetches and refreshes, so two builds never run at once. (PRD-0002 T-011 T-019)

#### Scenario: Nothing new
- **WHEN** a run's refetches find every page unchanged
- **THEN** the run rebuilds nothing

#### Scenario: An unknown tag on the daily path
- **WHEN** a stored page carries `Zorbulating the Flux Capacitor` and the loop runs
- **THEN** the run records no error and makes a build current
- **AND** the build's `unknown_tags` counts `zorbulating the flux capacitor` once per use

### Requirement: Run records
Each run SHALL be recorded with its start and finish times; the status and Event Notification fetch counts (`stored`, `unchanged`, `missing`, `skipped`), null when the run didn't fetch; the last day of a `NUC_STATUS` and of a scram dataset it fetched; its EIA-923 fetch counts as `eia923`, null when it didn't fetch EIA-923; the build table it rebuilt or updated, null when the ledger was current; and its errors. (PRD-0002 T-011 T-015 T-019, PRD-0003 T-008, PRD-0010 T-002)

#### Scenario: A recorded run
- **WHEN** a fetching run that rebuilt is recorded
- **THEN** the newest runs read back as exactly that run, naming the current build's table

#### Scenario: The EIA-923 counts
- **WHEN** a run stores two EIA-923 years after one 404, and the same day's next run fetches none
- **THEN** the first records `eia923` with 2 `stored` and 1 `missing`, which `/status` reads back
- **AND** the second records `eia923` as null

#### Scenario: The current year fails after the previous one lands
- **WHEN** a run stores the previous EIA-923 year and the current year's request fails
- **THEN** the run records `eia923` with the previous year's counts, 1 `stored` and 1 `missing`
- **AND** the failure lands in `errors`
