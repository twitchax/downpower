"""Writes the EIA-923 fixture zips beside this file, one per layout the parser reads.

Each zip mimics EIA's own for that year: the member names, sheet names, title rows above the
header, header spellings, and the cell types (`.xls` unit IDs as floats, `.` for a blank). The
values are made up, around Browns Ferry (plant 46). Nothing in the Rust toolchain writes `.xls`,
so the fixtures are committed and this script only regenerates them:

    uv run -q --with xlwt --with openpyxl python -I make.py
"""

import io
import pathlib
import zipfile

import openpyxl
import xlwt

HERE = pathlib.Path(__file__).resolve().parent
ABBR = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
NAMES = ["January", "February", "March", "April", "May", "June", "July", "August", "September",
         "October", "November", "December"]


def xls(sheets):
    book = xlwt.Workbook()
    for name, rows in sheets:
        sheet = book.add_sheet(name)
        for r, row in enumerate(rows):
            for c, value in enumerate(row):
                if value is not None:
                    sheet.write(r, c, value)
    out = io.BytesIO()
    book.save(out)
    return out.getvalue()


def xlsx(sheets):
    book = openpyxl.Workbook()
    book.remove(book.active)
    for name, rows in sheets:
        sheet = book.create_sheet(name)
        for row in rows:
            sheet.append(row)
    out = io.BytesIO()
    book.save(out)
    return out.getvalue()


def write(name, members):
    with zipfile.ZipFile(HERE / name, "w", zipfile.ZIP_DEFLATED) as z:
        for member, data in members:
            z.writestr(member, data)


def titles(n, text):
    return [[text]] + [[] for _ in range(n - 1)]


# Page 1 through 2010: header on row 8, upper-case month columns, `Nuclear Unit I.D.`.
OLD_PAGE1 = ["Plant ID", "Combined Heat & Power Plant", "Nuclear Unit I.D.", "Plant Name",
             "Reported Prime Mover", "Reported Fuel Type Code", "AER Fuel Type Code"] \
    + [f"QUANTITY_{m}" for m in ABBR] + [f"NETGEN_{m}" for m in ABBR] \
    + ["TOTAL_FUEL_CONSUMPTION_QUANTITY", "NET_GENERATION_(megawatthours)", "YEAR"]


def old_row(plant, unit, name, mover, fuel, netgen, year):
    total = sum(v for v in netgen if isinstance(v, (int, float)))
    return [plant, "N", unit, name, mover, fuel, fuel] + [0.0] * 12 + netgen + [0.0, total, year]


def old_page1(year, rows):
    return ("Page 1 Generation and Fuel Data",
            titles(7, f"EIA-906/920 Monthly Time Series File, {year}") + [OLD_PAGE1] + rows)


# 2003: EIA-906/920, one workbook, no Schedule 8.
BF2_2003 = [801234.0, 722000.5, 790000.0, 512000.0, 0.0, -3210.0, 640000.0, 650500.0, 700000.0,
            790000.0, 780000.0, 805000.0]
BF3_2003 = [790000.0] * 6 + [655000.0, 641000.0] + [770000.0] * 4
write("f906920_2003.zip", [
    ("f906920_2003.xls", xls([
        old_page1(2003, [
            old_row(3.0, None, "Barry", "ST", "BIT", [100.0] * 12, 2003),
            old_row(46.0, 2.0, "Browns Ferry", "ST", "NUC", BF2_2003, 2003),
            old_row(46.0, 3.0, "Browns Ferry", "ST", "NUC", BF3_2003, 2003),
            # EIA sometimes splits a unit's month across two rows (plant 6122, June 2004).
            old_row(46.0, 3.0, "Browns Ferry", "ST", "NUC", [None] * 5 + [1234.0] + [None] * 6, 2003),
            old_row(99999.0, 1.0, "State-Fuel Level Increment", "ST", "NUC", [0.0] * 12, 2003),
        ]),
        ("Page 2 Stocks Data", [["Plant ID"], [46.0]]),
    ])),
])

# 2008 and 2009 file Schedule 8D as annual peaks: no Month column.
ANNUAL_8D = ["Year", "Plant ID", "Cooling System ID", "Cooling System Status", "Annual Chlorine",
             "Annual Withdrawal Rate", "Annual Discharge Rate", "Annual Consumption Rate",
             "Intake Peak Winter Temperature", "Intake Peak Summer Temperature",
             "Outlet Peak Winter Temperature", "Outlet Peak Summer Temperature"]
write("f923_2009.zip", [
    ("2009 Nonutility Source and Disposition.xls", xls([("Nonutility Schedule 6", [["Plant ID"]])])),
    ("EIA923 SCHEDULES 2_3_4_5 M Final 2009 REVISED 05252011.XLS", xls([
        old_page1(2009, [old_row(46.0, 1.0, "Browns Ferry", "ST", "NUC", [900000.0] * 12, 2009)]),
    ])),
    ("SCHEDULE 3A 5A 8A 8B 8C 8D 8E 8F REVISED 2009 04112011.xls", xls([
        ("Layout and Users Guide", [["Schedule 8"]]),
        ("Cooling Operations", titles(4, "SCHEDULE 8. PART D.  COOLING SYSTEM INFORMATION, ANNUAL OPERATIONS")
         + [ANNUAL_8D, [2009.0, 46.0, "SITE", "OP", 0.0, 2000.0, 2000.0, 1.0, 55.0, 88.0, 60.0, 91.0]]),
    ])),
])

# 2010: the last .xls year, and the first with monthly Schedule 8D.
MONTHLY_8D_2010 = ["Year", "Month", "Plant ID", "Cooling System ID", "Cooling System Status",
                   "Hours in Service", "Chlorine", "Diversion Rate", "Withdrawal Rate",
                   "Discharge Rate", "Consumption Rate", "Method for Flow Rates",
                   "Intake AverageTemperature", "Intake Maximum Temperature",
                   "Discharge Average Temperature", "Discharge Maximum Temperature",
                   "Method for Temperatures"]


def d8(year, month, plant, system, intake_avg, intake_max, out_avg, out_max):
    return [year, month, plant, system, "OP", 744.0, 0.0, 0.0, 2000.0, 2000.0, 1.0, "Estimated",
            intake_avg, intake_max, out_avg, out_max, "Measured"]


BF1_2010 = [900000.0, 820000.0, 905000.0, 870000.0, 880000.0, 760000.0, 621000.0, 459000.0,
            767000.0, 890000.0, 880000.0, 905000.0]
write("f923_2010.zip", [
    ("2010 Nonutility Source and Disposition.xls", xls([("Schedule 6", [["Plant ID"]])])),
    ("EIA923 SCHEDULES 2_3_4_5 Final 2010.xls", xls([
        old_page1(2010, [
            old_row(46.0, 1.0, "Browns Ferry", "ST", "NUC", BF1_2010, 2010),
            old_row(46.0, None, "Browns Ferry", "IC", "DFO", [1.0] * 12, 2010),
        ]),
    ])),
    ("SCHEDULE 3A 5A 8A 8B 8C 8D 8E 8F 2010 on NOV 30 2011.xls", xls([
        ("Layout and Users Guide", [["Schedule 8"]]),
        ("Cooling Operations", titles(4, "SCHEDULE 8. PART D.  COOLING SYSTEM INFORMATION, MONTHLY OPERATIONS")
         + [MONTHLY_8D_2010,
            d8(2010.0, 7.0, 46.0, "SITE", 88.0, 92.0, 90.0, 91.0),
            d8(2010.0, 8.0, 46.0, "SITE", 89.0, 92.0, 89.0, 91.0),
            d8(2010.0, 8.0, 3.0, "1-3", 80.0, 84.0, 95.0, 101.0)]),
    ])),
])

# 2011: .xlsx, header on row 6, `Netgen_Jan`, sheet `8D Cooling Operations`.
NEW_PAGE1_2011 = ["Plant Id", "Combined Heat & Power Plant", "Nuclear Unit Id", "Plant Name",
                  "Reported Prime Mover", "Reported Fuel Type Code", "AER Fuel Type Code"] \
    + [f"Quantity_{m.title()}" for m in ABBR] + [f"Netgen_{m.title()}" for m in ABBR] \
    + ["Total Fuel Consumption Quantity", "Net Generation (Megawatthours)", "YEAR"]
MONTHLY_8D_2011 = [h.replace("AverageTemperature", "Average Temperature") for h in MONTHLY_8D_2010]
BF2_2011 = [900001, 820002, 905003, 870004, 880005, 760006, 700007, 690008, 767009, 890010, 880011,
            905012]
write("f923_2011.zip", [
    ("EIA923_Schedule_8_PartsA-F_EnvData_2011_Final_Revision.xlsx", xlsx([
        ("8A Byproduct Disposition", [["Plant ID"]]),
        ("8D Cooling Operations", titles(4, "Annual Environmental Information, Schedule 8. Part D.")
         + [MONTHLY_8D_2011, d8(2011, 6, 46, "SITE", 84, 88, 90, 90)]),
        ("Table Layout", [["Year"]]),
    ])),
    ("EIA923_Schedules_2_3_4_5_2011_Final_Revision.xlsx", xlsx([
        ("Page 1 Generation and Fuel Data", titles(5, "EIA-923 Monthly Generation and Fuel Consumption")
         + [NEW_PAGE1_2011, [46, "N", "2", "Browns Ferry", "ST", "NUC", "NUC"] + [0] * 12 + BF2_2011
            + [0, sum(BF2_2011), 2011]]),
    ])),
])

# 2024: header words split by newlines, `.` for a blank, and the Puerto Rico and storage sheets.
NEW_PAGE1_2024 = ["Plant Id", "Combined Heat And\nPower Plant", "Nuclear Unit Id", "Plant Name",
                  "Reported\nPrime Mover", "Reported\nFuel Type Code", "MER\nFuel Type Code",
                  "Balancing\nAuthority Code", "Respondent\nFrequency"] \
    + [f"Quantity\n{m}" for m in NAMES] + [f"Netgen\n{m}" for m in NAMES] \
    + ["Total Fuel Consumption\nQuantity", "Net Generation\n(Megawatthours)", "YEAR"]
MONTHLY_8D_2024 = ["Year", "Month", "Plant ID", "Cooling System\nID", "Type of Cooling System",
                   "Cooling System\nStatus", "Hours in Service", "Chlorine \n(thousand lbs)",
                   "Diversion Rate \n(gallons per minute)", "Withdrawal Rate \n(gallons per minute)",
                   "Discharge Rate \n(gallons per minute)", "Consumption Rate \n(gallons per minute)",
                   "Method for Flow Rates", "Intake Average\nTemperature (ºF)",
                   "Intake Maximum\nTemperature (ºF)", "Discharge Average\nTemperature (ºF)",
                   "Discharge Maximum\nTemperature (ºF)", "Method for Temperatures"]


def d8_2024(month, plant, system, intake_avg, intake_max, out_avg, out_max):
    return [2024, month, plant, system, "Once through", "OP", 744, 2, ".", 2000, 2000, 1,
            "Estimated", intake_avg, intake_max, out_avg, out_max, "Measured"]


BF3_2024 = [899000, 385000, 162000, 904000, 914000, 834000, 877000, 875000, 860000, 669000,
            905000, "."]


def page1_2024(rows):
    return titles(5, "EIA-923 Monthly Generation and Fuel Consumption") + [NEW_PAGE1_2024] + rows


def row_2024(plant, unit, fuel, netgen):
    total = sum(v for v in netgen if isinstance(v, int))
    return [plant, "N", unit, "Browns Ferry", "ST", fuel, fuel, "TVA", "M"] + [0] * 12 + netgen \
        + [0, total, 2024]


write("f923_2024.zip", [
    ("EIA923_Schedule_8_Annual_Envir_Infor_2024_Final.xlsx", xlsx([
        ("8A Annual Byproduct Disposition", [["Plant ID"]]),
        ("8D Cooling System Information", titles(4, "Annual Environmental Information, Schedule 8. Part D.")
         + [MONTHLY_8D_2024,
            d8_2024(7, 46, "SITE", 87, 90, 89, 90),
            d8_2024(7, 6001, "PLANT", ".", ".", ".", "."),
            d8_2024(7, 869, "PLANT", 75, 81, 95, 99),
            # EIA files 0 for a temperature a plant didn't measure.
            d8_2024(8, 869, "PLANT", 0, 0, 96, 99)]),
        ("File Layout", [["Year"]]),
    ])),
    ("EIA923_Schedules_2_3_4_5_M_12_2024_Final.xlsx", xlsx([
        ("Page 1 Generation and Fuel Data", page1_2024([
            row_2024(46, "3", "NUC", BF3_2024),
            row_2024(46, ".", "NG", [5] * 12),
            row_2024(869, "2", "NUC", [700000] * 12),
            row_2024(6001, "1", "NUC", [600000] * 12),
            row_2024(99999, "1", "NUC", [0] * 12),
        ])),
        ("Page 1 Puerto Rico", page1_2024([row_2024(7777, "1", "NUC", [1] * 12)])),
        ("Page 1 Energy Storage", page1_2024([])),
    ])),
    ("EIA923_Schedules_6_7_NU_SourceNDisposition_2024_Final.xlsx", xlsx([("Source_and_disposition", [["Plant Id"]])])),
])
