# environment Specification

## Purpose
Environmental losses by cooling group: each unit's cooling from EIA-860, reviewed into `catalog/cooling.csv`; the five groups that place each unit by where its waste heat goes; the environment series a rebuild collects; and `/environment`, which compares the groups' losses to environmental causes as shares of their net capacity.

## Requirements
### Requirement: The cooling catalog
`catalog/cooling.csv` SHALL hold one row per unit in `catalog/units.csv`, standing for every year: docket, name, EIA's cooling IDs, type and water codes, water source, a reviewed water body, the EIA-860 year and a note. Its check SHALL fail when a unit has no row, or a row repeats a docket, misnames its unit, lacks a cooling ID, carries an unknown code or codes no group describes, has a blank or padded water body, or a year before 2010. (PRD-0009 T-001)

#### Scenario: A unit with no row
- **WHEN** the table holds Browns Ferry 1's row and the units include Diablo Canyon 1
- **THEN** the check fails, naming Diablo Canyon 1

#### Scenario: The committed catalog
- **WHEN** the committed `catalog/cooling.csv` is checked against `catalog/units.csv`
- **THEN** every unit has one row
- **AND** Browns Ferry 1 is Once-through with helper towers and Diablo Canyon 1 Once-through, sea or estuary

### Requirement: Five cooling groups
A unit's group SHALL follow from its codes and water type: once-through cooling (`ON`, `OF`, `OS`, `OC`) beside a tower, `HT`, `OT` or `RC` system is Once-through with helper towers; once-through alone is Once-through, sea or estuary on saline or brackish water and Once-through, river or lake on fresh or reclaimed water; otherwise `RC` is Pond, lake or canal, and a tower (`RN`, `RI`, `RF`) Cooling tower. (PRD-0009 T-001)

#### Scenario: Helpers filed as other
- **WHEN** a unit's codes are `ON+OT` on fresh water, as Browns Ferry, Sequoyah and Monticello file theirs
- **THEN** it is Once-through with helper towers

#### Scenario: Pond before tower
- **WHEN** a unit's codes are `RC+HT`, or `RN+OT`
- **THEN** the first is Pond, lake or canal and the second Cooling tower, on any water

#### Scenario: No group
- **WHEN** a row's codes are `DC`, `HRF`, `OT` or `HT` alone, or `ON` on water EIA calls other
- **THEN** no group describes it, and the catalog check fails

### Requirement: The environment series
A rebuild SHALL store, beside the trends, each catalog unit with rows: its cooling, and per month from the build's first month its in-service days, its net capacity energy (the day's rating × 24 h, on days that have one) and its lost output to each counted cause in both layers. The observed layer SHALL keep a day's loss only when the day's own reason names the cause, as `ledger` describes. (PRD-0009 T-002)

#### Scenario: An inherited cause
- **WHEN** Browns Ferry 1, rated 1,000 kW, inherits heat for 1,200 kWh on 2025-02-01 and its own reason names heat for 240 kWh on 02-05, with no rating on 02-03
- **THEN** February books 1,440 kWh of heat in the attributed layer and 240 in the observed
- **AND** 5 days and 96,000 kWh of capacity

### Requirement: The counted causes
`/environment` SHALL count heat, weather, marine life and unspecified environmental conditions (the Environmental family's fine causes) by default, and condenser inefficiency (Equipment's `main_condenser_inefficiencies`) only when the reader adds it. `causes` SHALL carry the set as slugs (`heat`, `weather`, `marine_life`, `unspecified`, `condenser`) in that order, left out at the default, empty for none, unknown slugs dropped. (PRD-0009 T-002 T-004)

#### Scenario: A permalink
- **WHEN** the state is 2010-06-01 to 2020-09-30, the observed layer, heat and condenser inefficiency counted, and the tables shown
- **THEN** its query is `?from=2010-06-01&to=2020-09-30&layer=observed&causes=heat,condenser&table=1`
- **AND** that query parses back to the same state

#### Scenario: Nothing counted
- **WHEN** the reader turns every cause off
- **THEN** the query carries `causes=`, and opening it counts none

#### Scenario: Condenser inefficiency
- **WHEN** a group's February holds 672,000 kWh of capacity and 500 kWh lost to condenser inefficiency alone
- **THEN** it reads 0.00% by default and 0.07% with `condenser` counted

### Requirement: The environment page
`/environment` SHALL show, under `Environmental losses`, an intro on what it counts, a filter row (the layer toggle, range presets and dates, and a toggle per cause, the group named `Causes counted`), the two charts and the unit table over the URL state's range, and caveats on EIA-860's single row per unit and on cause attribution. (PRD-0009 T-004)

#### Scenario: The page served
- **WHEN** `downpower serve` is up over the fixture raw store and a client GETs `/environment?causes=heat,condenser`
- **THEN** the page carries `Environmental losses`, `Lost output by month of the year`, `Lost output by year`, `By unit`, `Causes counted` and `Condenser inefficiency`

### Requirement: One line per cooling group
The charts SHALL plot each group's loss as a share of its net capacity, by month of the year (each calendar month summed across the range) and by year, one line per group with capacity, in the group order above, colored from `style/_groups.scss` with the helper-tower line and its keys dashed. A line SHALL break where its group has no capacity, draw a lone value as a level stroke, and fade into a partial year, starred as on `/trends`. (PRD-0009 T-003 T-004)

#### Scenario: A gap and a partial year
- **WHEN** sea plants have capacity in 2023, 2024 and a partial 2025, and river plants in 2023 and 2025 only
- **THEN** the columns read `2023`, `2024` and `2025*`
- **AND** the sea line is solid to 2024 and faded into 2025, and the river line is two level strokes

### Requirement: Environment readouts and tables
Hovering a column SHALL head its month or year (`(partial)` for a partial year) with all groups' loss together, `· X% of capacity, all groups`, and list each group with capacity, the highest first. `table=1` SHALL show each chart's table: a column for all groups, then one per group, `–` where a group had no capacity. (PRD-0009 T-004)

#### Scenario: July
- **WHEN** in July river, helper-tower and sea plants each hold 1,000 kWh of capacity and lose 30, 20 and 10 kWh, and the pond and tower groups hold none
- **THEN** the readout heads `Jul · 2.00% of capacity, all groups` and lists river at 3.00%, helper towers at 2.00% and sea at 1.00%
- **AND** the table's row reads `Jul`, `2.00%`, `1.00%`, `3.00%`, `2.00%`, `–`, `–`

### Requirement: The environment unit table
`/environment` SHALL list the units with 365 or more in-service days over the range, the largest share of capacity lost to the counted causes first, then by name, each with its group's key, EIA codes, water body, water type, unit-years, GWh lost to each counted cause and its share, under a caption giving all units' share. (PRD-0009 T-004)

#### Scenario: Too little exposure
- **WHEN** three units hold 3,653, 1,000 and 200 unit-days and lose 1%, 3% and 9% of capacity
- **THEN** the table lists the second, then the first

#### Scenario: A unit's row
- **WHEN** Browns Ferry 1 (`ON+OT`, fresh, the Tennessee River) holds 3,653 unit-days and loses 1,400 GWh to heat and 2,000 GWh to condenser inefficiency over 100,000 GWh of capacity
- **THEN** its cells read `ON+OT`, `Tennessee River`, `fresh`, `10.0`, `1400`, `0`, `0`, `0`, `1.40%`
- **AND** with condenser inefficiency counted they end `2000`, `3.40%`
