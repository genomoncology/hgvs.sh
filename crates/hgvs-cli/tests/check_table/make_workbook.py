"""Write everything.xlsx, a workbook with what people put into one: make_workbook.py (needs openpyxl).

The table begins at C4 of the second sheet. The people in it are made up.
"""

import datetime
import pathlib

from openpyxl import Workbook
from openpyxl.chart import BarChart, Reference
from openpyxl.comments import Comment
from openpyxl.formatting.rule import CellIsRule
from openpyxl.styles import Alignment, Font, PatternFill
from openpyxl.workbook.defined_name import DefinedName
from openpyxl.worksheet.datavalidation import DataValidation

HEAD = ["Person", "Gene", "cDNA", "Protein", "ACMG", "Seen", "Age", "Older"]
ROWS = [
    ["Ada Example", "KRAS", "c.34G>A", "p.Gly12Ser", "Pathogenic", 41],
    ["Bob Example", None, "c.35G>A", "p.Gly12Asp", "VUS", 7],
    ["Cyd Example", "CFTR", "c.1521_1523del", None, "Pathogenic", 63],
    ["Dan Example", datetime.date(2026, 9, 2), "c.35G>A", None, "LP", 12],
]


def main():
    """Build the sheets and save them."""
    book = Workbook()
    notes = book.active
    notes.title = "Read me & more"
    notes["A1"] = "Two people carry c.35G>A."
    notes["A2"] = "=SUM('Table S2'!I5:I8)"
    notes["A3"] = "the journal"
    notes["A3"].hyperlink = "https://example.org/paper"
    sheet = book.create_sheet("Table S2")
    sheet["A1"] = "Table S2. Variants of four people"
    sheet["A1"].font = Font(bold=True, size=14)
    sheet.merge_cells("A1:Z1")
    for column, text in enumerate(HEAD, 3):
        cell = sheet.cell(4, column, text)
        cell.font = Font(bold=True, color="FFFFFF")
        cell.fill = PatternFill("solid", fgColor="1F4E79")
    for row, (person, gene, dna, protein, acmg, age) in enumerate(ROWS, 5):
        values = [person, gene, dna, protein, acmg, datetime.date(2024, 5, row), age]
        for column, value in enumerate(values, 3):
            sheet.cell(row, column, value)
        sheet.cell(row, 10, f"=I{row}+1")
    sheet.merge_cells("D5:D6")
    sheet["D5"].alignment = Alignment(vertical="center")
    sheet["D8"].number_format = "d-mmm"
    # A person colored whole rows, so there are empty cells where ours go.
    for column in range(11, 16):
        sheet.cell(6, column).fill = PatternFill("solid", fgColor="FFF2CC")
    sheet["E7"].comment = Comment("Seen in both parents", "A reader")
    sheet.column_dimensions["C"].width = 24
    sheet.column_dimensions["I"].hidden = True
    sheet.row_dimensions[6].hidden = True
    sheet.freeze_panes = "D5"
    sheet.auto_filter.ref = "C4:J8"
    sheet.conditional_formatting.add("I5:I8", CellIsRule("greaterThan", ["40"], fill=PatternFill(bgColor="FFC7CE")))
    check = DataValidation("list", formula1='"Pathogenic,VUS,LP"')
    check.add("G5:G8")
    sheet.add_data_validation(check)
    chart = BarChart()
    chart.add_data(Reference(sheet, min_col=9, min_row=4, max_row=8), titles_from_data=True)
    sheet.add_chart(chart, "C12")
    book.defined_names["Ages"] = DefinedName("Ages", attr_text="'Table S2'!$I$5:$I$8")
    lists = book.create_sheet("Lists")
    lists["A1"] = "Pathogenic"
    lists.sheet_state = "hidden"
    book.properties.creator = "hgvs.sh"
    book.properties.created = book.properties.modified = datetime.datetime(2026, 12, 22)
    book.save(pathlib.Path(__file__).with_name("everything.xlsx"))


main()
