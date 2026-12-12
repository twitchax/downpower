# environment Specification

## Purpose
Environmental losses by cooling group, and what a unit at full power makes short of its winter: each unit's cooling from EIA-860, reviewed into `catalog/cooling.csv`; the five groups that place each unit by where its waste heat goes; EIA-923's monthly generation and Schedule 8D's cooling-water temperatures, joined to each unit; the environment series a rebuild collects, with the full-power shortfall; and `/environment`, which compares the groups' losses to environmental causes as shares of their net capacity and their shortfall as a share of winter output.

## Requirements
### Requirement: The cooling catalog
`catalog/cooling.csv` SHALL hold one row per unit in `catalog/units.csv`, standing for every year: docket, name, EIA's cooling IDs, a reviewed EIA-923 ID, type and water codes, water source, a reviewed water body, the EIA-860 year and a note. Its check SHALL fail when a unit has no row, or a row repeats a docket, misnames its unit, lacks a cooling ID, carries an unknown code or codes no group describes, has a blank or padded water body, or a year before 2010. (PRD-0009 T-001, PRD-0010 T-003)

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

### Requirement: The reviewed EIA-923 cooling ID
A row's `eia923_cooling_id` SHALL be blank unless reviewed, naming the one system ID the unit's plant files Schedule 8D under when it is none of the row's cooling IDs. The catalog check SHALL fail when it is padded, holds more than one ID, or repeats one of the row's cooling IDs. (PRD-0010 T-003)

#### Scenario: A padded or repeated ID
- **WHEN** Diablo Canyon 1's row (cooling ID `NSS1`) gives ` 2`, or `NSS1`, as its EIA-923 cooling ID
- **THEN** the check fails quoting `" 2"`, or saying the ID is already a cooling ID

#### Scenario: The committed catalog
- **WHEN** the committed `catalog/cooling.csv` is read
- **THEN** Seabrook 1, whose EIA-860 ID is `001`, carries `1`, and Vogtle 1 and Vogtle 4 carry `1-2` and `3-4`
- **AND** Robinson 2 carries none, joining by its own `2`

### Requirement: The Schedule 8D join
A unit's cooling SHALL join a year of Schedule 8D at its own EIA plant: the rows under one of its cooling IDs; failing those, the plant's `PLANT` rows; failing those, the rows under its reviewed EIA-923 cooling ID; failing all three, nothing. The first that matches any row that year decides, even when its temperatures are blank. (PRD-0010 T-003)

#### Scenario: Cooling ID before the plant row
- **WHEN** Browns Ferry 1 (plant 46, cooling ID `SITE`) meets plant 46's `PLANT` and `SITE` rows and plant 3's `SITE` row
- **THEN** it joins plant 46's `SITE` row alone
- **AND** with no `SITE` row there, it joins the `PLANT` row

#### Scenario: The reviewed ID last
- **WHEN** a unit reviewed to `1-2` meets its plant's `1-2` and `3-4` rows
- **THEN** it joins `1-2`
- **AND** when the plant also files a `PLANT` row, it joins that instead

#### Scenario: Nothing matches
- **WHEN** Browns Ferry 1's plant files only an `OTHER` system, or nothing
- **THEN** it joins nothing

### Requirement: EIA-923 generation
Parsing a year's EIA-923 zip SHALL read Page 1 (`Page 1 Generation and Fuel Data`) in every layout from 2003: each `NUC` row's monthly net generation in MWh by plant and nuclear unit ID, a unit's rows summed, a negative month kept, a blank or `.` month read as none, and plant 99999 dropped. It SHALL fail on a zip without a generation workbook, a sheet missing a column it reads, or a nuclear row without a unit ID. (PRD-0010 T-001)

#### Scenario: The 2003 layout
- **WHEN** the 2003 fixture's Page 1 holds Browns Ferry 2 and 3, a coal row, plant 99999 and a second row for unit 3's June
- **THEN** it reads plant 46's units 2 and 3 alone, unit 2's June at `-3210` MWh
- **AND** unit 3's June is its two rows summed

#### Scenario: The 2024 layout
- **WHEN** the 2024 fixture's Browns Ferry 3 reads `.` for December, beside a `Page 1 Puerto Rico` sheet
- **THEN** its December is none, and the Puerto Rico sheet adds nothing

#### Scenario: Not an EIA-923 zip
- **WHEN** the bytes parsed are a text file
- **THEN** parsing fails

### Requirement: Schedule 8D temperatures
Parsing SHALL read Schedule 8D's monthly sheet, from 2010, as each cooling system's month: plant, system ID (`PLANT` for a row standing for the whole plant), and its intake and discharge temperatures, average and maximum, in °F, keeping only the plants Page 1 has nuclear rows for. A temperature of `.`, blank or 0 °F SHALL read as none. The annual sheet of 2008 and 2009, and a year with no Schedule 8 workbook, SHALL give none. (PRD-0010 T-001)

#### Scenario: The 2010 layout
- **WHEN** the 2010 fixture holds Browns Ferry's `SITE` system for July and August and a coal plant's system
- **THEN** it reads the two `SITE` months alone, July's intake averaging 88 °F

#### Scenario: An annual year
- **WHEN** the 2009 fixture's Schedule 8D gives one peak per season
- **THEN** it reads no temperatures, and Page 1's generation still

#### Scenario: Blanks
- **WHEN** the 2024 fixture's Farley `PLANT` row reads `.` throughout and Dresden's August intake reads 0 °F
- **THEN** Farley's temperatures and Dresden's August intake are none, and Dresden's August discharge reads 96 °F

### Requirement: The EIA-923 a rebuild reads
A rebuild SHALL read each year's newest stored EIA-923 body (as `raw-store` describes) as its record's year, taking each catalog unit's net generation in whole kWh and, through its Schedule 8D join, each month's mean of its joined systems' average intake and of their average discharge temperatures, to a tenth of a degree. Rows naming units outside the catalog SHALL be passed by, and a stored year that doesn't parse SHALL fail the rebuild. (PRD-0010 T-004)

#### Scenario: Two systems
- **WHEN** Robinson 2's systems `1` and `2` average 80 °F and 84.1 °F of intake in July 2015, only `1` giving a discharge (100 °F), and a third system 50 °F
- **THEN** its July reads 82.1 °F intake and 100 °F discharge
- **AND** its January's 500,000.5 MWh read as 500,000,500 kWh

#### Scenario: The 2024 fixture
- **WHEN** the 2024 fixture is the one stored year
- **THEN** Browns Ferry 3's July reads 87 °F intake and 89 °F discharge by its cooling ID, and Dresden 2's 75 °F and 95 °F by its plant's `PLANT` row

### Requirement: The environment series
A rebuild SHALL store, beside the trends, each catalog unit with rows: its cooling, and per month from the build's first month its in-service days, its net capacity energy (the day's rating × 24 h, on days that have one) and its lost output to each counted cause in both layers. The observed layer SHALL keep a day's loss only when the day's own reason names the cause, as `ledger` describes. (PRD-0009 T-002)

#### Scenario: An inherited cause
- **WHEN** Browns Ferry 1, rated 1,000 kW, inherits heat for 1,200 kWh on 2025-02-01 and its own reason names heat for 240 kWh on 02-05, with no rating on 02-03
- **THEN** February books 1,440 kWh of heat in the attributed layer and 240 in the observed
- **AND** 5 days and 96,000 kWh of capacity

### Requirement: Full-power months
A unit-month SHALL be full-power when every day of it is a ledger row at 100% or attributed to a cause in `no_lost_output` (as `ledger` describes). Each full-power month EIA-923 gives net generation SHALL enter the environment series' full-power months, unless it is a disagreement. A month missing a day's row, or holding a derate or an outage day, is not full-power. (PRD-0010 T-004)

#### Scenario: Browns Ferry 3 from December 2009
- **WHEN** it reads 100% but for a February day at 98% reading `100% electrical capability`, a day in April lost to its condenser, a refueling outage in May and no row on July 4, with EIA-923 for every month
- **THEN** December to March, June and August are full-power, and April, May and July are not

#### Scenario: No EIA-923 rows
- **WHEN** Browns Ferry 2 reads 100% all along but for a July derate, and EIA-923 names it nowhere
- **THEN** it carries no full-power month

### Requirement: Fuel cycles and the winter rate
A full-power month's fuel cycle SHALL be the count of the unit's refueling outages (as `ledger` counts them) that began before it. A cycle's winter rate SHALL be the net generation of its full-power December, January and February months over their hours, and each of its months' winter output that rate times the month's hours. A cycle with no such month has no winter, and its months SHALL be excluded from the shortfall. (PRD-0010 T-004)

#### Scenario: A winter, then a refueling outage
- **WHEN** Browns Ferry 3 makes 744,000 MWh in January 2010, 672,000 in February and 736,560 in March, refuels in May and is at full power in June
- **THEN** March's winter output is 744,000 MWh and its shortfall 7,440 MWh
- **AND** June is in cycle 1, which has no winter, so it is excluded

### Requirement: Disagreements
A full-power month whose EIA-923 generation is under half its net capacity energy, or over one and a half times it, SHALL be a disagreement: left out of the shortfall and of every winter, and counted. A month without net capacity energy SHALL stand unchecked. (PRD-0010 T-004)

#### Scenario: Nothing in December, too much in August
- **WHEN** Browns Ferry 3, rated 1 GW, is at full power in December 2009 with EIA-923 at 0 MWh, and in August 2010 at 1,200,000 MWh against 744,000 MWh of capacity
- **THEN** both are disagreements, and the cycle's winter is January and February alone

### Requirement: The full-power shortfall
A full-power month's shortfall SHALL be its winter output less its net generation, in kWh, negative when the month beats its winter and kept. Summed over unit-months it SHALL read as a share of their summed winter output. It SHALL stay apart from reported power reduction: collecting it SHALL change none of the environment series' days, capacity or losses, and it adds to no total. (PRD-0010 T-004)

#### Scenario: Short of its winter, or over it
- **WHEN** a month with a winter output of 1,000 kWh makes 990 kWh, or 1,010 kWh
- **THEN** its shortfall is 10 kWh, or `-10` kWh
- **AND** a month with no winter has none

#### Scenario: Reported power reduction unchanged
- **WHEN** the series is collected with and without EIA-923
- **THEN** every unit's days, capacity and losses are the same, a July heat derate's included

### Requirement: Shortfall coverage
Over a range, the shortfall SHALL count the full-power unit-months with a winter, those excluded for want of one and the fuel cycles they fall in, and the disagreements, and `/environment` SHALL state the counts under `At full power` and under either shortfall figure on a finding's page (as `findings` describes). (PRD-0010 T-004 T-005)

#### Scenario: Two units
- **WHEN** one unit has 2 full-power months with a winter and 1 without, and another 2 without in one cycle and 1 disagreement
- **THEN** the range counts 2 months, 3 excluded in 2 cycles, and 1 disagreement
- **AND** January 2025 alone counts 1 month, 1 excluded in 1 cycle, and no disagreement

#### Scenario: The coverage line
- **WHEN** the range counts 14,170 months, 536 excluded in 125 cycles, and 7 disagreements
- **THEN** the page reads `14,170 full-power unit-months counted. Left out: 536 in 125 fuel cycles without a winter at full power, and 7 whose EIA generation is under half or over one and a half times the unit's capacity.`
- **AND** a count of one reads `1 full-power unit-month` and `1 fuel cycle`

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
`/environment` SHALL show, under `Environmental losses`, an intro on what it counts, saying the range applies to every chart and the layer and causes to the derates alone; a filter row (the layer toggle, range presets and dates, and a toggle per cause, the group named `Causes counted`); the two loss charts; an `At full power` section; the unit table; and caveats on EIA-860's single row per unit and on cause attribution. (PRD-0009 T-004, PRD-0010 T-005)

#### Scenario: The page served
- **WHEN** `downpower serve` is up over the fixture raw store and a client GETs `/environment?causes=heat,condenser`
- **THEN** the page carries `Environmental losses`, `Lost output by month of the year`, `Lost output by year`, `By unit`, `Causes counted` and `Condenser inefficiency`

#### Scenario: The full-power section
- **WHEN** a client GETs `/environment`
- **THEN** the page carries `At full power`, `Full-power shortfall by month of the year` and `Full-power shortfall against intake temperature`

### Requirement: The full-power section
The `At full power` section SHALL say what the shortfall measures and that the layer and causes don't apply to it, then give its coverage, the shortfall by month of the year and the shortfall against intake temperature. The section's figures, its coverage and the unit table's shortfall columns SHALL follow the URL state's range alone. (PRD-0010 T-005)

#### Scenario: A layer, a cause and a range
- **WHEN** the reader switches to the observed layer, counts condenser inefficiency, then sets the range to start on 2025-02-01
- **THEN** the shortfall figures, coverage and columns hold through the first two
- **AND** after the third they count only the months from February 2025

### Requirement: One line per cooling group
The loss charts SHALL plot each group's loss as a share of its net capacity, by month of the year (each calendar month summed across the range) and by year, one line per group with capacity, in the group order above, colored from `style/_groups.scss` with the helper-tower line and its keys dashed. A line SHALL break where its group has no capacity, draw a lone value as a level stroke, and fade into a partial year, starred as on `/trends`. (PRD-0009 T-003 T-004)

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

### Requirement: The shortfall by month of the year
The `shortfall-by-month` figure SHALL plot each group's shortfall as a share of its winter output for each calendar month summed across the range, its lines, readouts and table as the loss charts' are but `of winter output`, `–` where a group counts no month. Its scale SHALL reach below zero when a value does, and a share that rounds to zero SHALL read `0.00%`, never `-0.00%`. (PRD-0010 T-005)

#### Scenario: Helper towers beat their winter in January
- **WHEN** helper towers are 4% short in July and 0.6% over in January, and sea plants 1% short every month
- **THEN** the scale runs from `-1%` to 4%, and July's readout heads `Jul · 1.75% of winter output, all groups`, helper towers at 4.00% first
- **AND** the table's January row reads `Jan`, `0.60%`, `1.00%`, `–`, `-0.60%`, `–`, `–`

#### Scenario: Near zero
- **WHEN** shares of `-0.004%` and `-0.006%` are shown
- **THEN** they read `0.00%` and `-0.01%`

### Requirement: The shortfall against intake temperature
The `shortfall-by-intake` figure SHALL draw a panel per cooling group, in group order, on shared axes, each headed by its group's key, name and `{n} unit-months`, with a dot for each full-power unit-month in the range that has a winter and an intake temperature: its average intake in °F across, its shortfall as a share of winter output up. The x axis SHALL carry its unit on its top tick alone. (PRD-0010 T-005)

#### Scenario: Two groups
- **WHEN** 1,000 helper-tower months from 40 °F to 95 °F and one tower month are drawn
- **THEN** five panels hold 0, 0, 1,000, 0 and 1 dots, sea first
- **AND** the x axis reads `40`, `60`, `80`, `100 °F`

### Requirement: The intake figure's axis ends
The intake figure's y axis SHALL span, on round ticks, every dot but the thousandth (rounded down) at each end, reaching below zero when the dots it keeps do. A dot past the axis SHALL sit on its edge as a square, and the figure SHALL count them: `{n} unit-months past the y axis sit on its edge, square.` (PRD-0010 T-005)

#### Scenario: One month booked to the wrong twin
- **WHEN** 999 helper-tower months are 2% short, one 30% short, and a tower month 1% short
- **THEN** the axis runs from 0% to 2%
- **AND** the 30% month alone sits on its top edge, past the axis

### Requirement: The intake readout
Hovering a panel SHALL ring the dot nearest the pointer within 12 px and read out `{unit} · {Mon} {year}`, its share of winter output, `{x.x} GWh short` or `{x.x} GWh over its winter`, and `{x.x} °F intake`. (PRD-0010 T-005)

#### Scenario: Browns Ferry 1 in July 2019
- **WHEN** the pointer rests on Browns Ferry 1's July 2019, 4.1% short at 86 °F
- **THEN** the readout reads `Browns Ferry 1 · Jul 2019`, `4.10% of winter output`, `0.0 GWh short`, `86.0 °F intake`
- **AND** a month 2 GWh over its winter reads `2.0 GWh over its winter`

#### Scenario: The nearest dot within reach
- **WHEN** a 400 by 300 px panel has dots at (200, 150) and (208, 150) px
- **THEN** a pointer at (207, 151) takes the second and one at (199, 150) the first
- **AND** one at (100, 150) takes none

### Requirement: The intake table
With `table=1`, the intake figure SHALL show a row per round step of intake temperature, finer than its axis, the last step taking its top: all groups' and each group's shortfall summed as a share of winter output with its unit-months, `X% (n)`, or `–` without any. (PRD-0010 T-005)

#### Scenario: From 40 °F to 95 °F
- **WHEN** 999 helper-tower months from 40 °F to 89.9 °F are each 2% short, beside one at 95 °F 30% short and a tower month at 60 °F 1% short
- **THEN** the table has six rows, `40–50 °F` to `90–100 °F`
- **AND** the `60–70 °F` row reads `2.00% (201)`, `–`, `–`, `2.00% (200)`, `–`, `1.00% (1)`

### Requirement: The environment unit table
`/environment` SHALL list the units with 365 or more in-service days over the range, the largest share of capacity lost to the counted causes first, then by name, each with its group's key, EIA codes, water body, water type, unit-years, GWh lost to each counted cause and its share, and its full-power shortfall in GWh and as a share of winter output (`–` without a month counted), under a caption giving all units' share. (PRD-0009 T-004, PRD-0010 T-005)

#### Scenario: Too little exposure
- **WHEN** three units hold 3,653, 1,000 and 200 unit-days and lose 1%, 3% and 9% of capacity
- **THEN** the table lists the second, then the first

#### Scenario: A unit's row
- **WHEN** Browns Ferry 1 (`ON+OT`, fresh, the Tennessee River) holds 3,653 unit-days, loses 1,400 GWh to heat and 2,000 GWh to condenser inefficiency over 100,000 GWh of capacity, and falls 2,600 GWh short of 100,000 GWh of winter output
- **THEN** its cells read `ON+OT`, `Tennessee River`, `fresh`, `10.0`, `1400`, `0`, `0`, `0`, `1.40%`, `2600`, `2.60%`
- **AND** with condenser inefficiency counted its causes end `2000`, `3.40%`

#### Scenario: Over its winter, or no month counted
- **WHEN** the same unit makes 1,600 GWh more than its winter output, or counts no full-power month with a winter
- **THEN** its last two cells read `-1600`, `-1.60%`, or `–`, `–`
