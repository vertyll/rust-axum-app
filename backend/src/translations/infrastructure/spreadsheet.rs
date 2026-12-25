//! The catalogue as an XLSX sheet a translator edits: a row per key, a column
//! per language.

use std::io::Cursor;

use calamine::{Data, Range, Reader, Xlsx};
use rust_xlsxwriter::{Format, Workbook, XlsxError};

use crate::translations::domain::{ImportedRow, LocalizedText, Translation, TranslationsError};

pub const CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

const SHEET_NAME: &str = "translations";
const HEADERS: [&str; 3] = ["key", "pl", "en"];
const COLUMN_WIDTHS: [f64; 3] = [50.0, 80.0, 80.0];

pub fn write(translations: &[Translation]) -> Result<Vec<u8>, TranslationsError> {
    sheet(translations).map_err(|err| TranslationsError::ExportFailure(err.to_string()))
}

fn sheet(translations: &[Translation]) -> Result<Vec<u8>, XlsxError> {
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    let bold = Format::new().set_bold();
    worksheet.set_name(SHEET_NAME)?;
    worksheet.set_freeze_panes(1, 1)?;
    for (column, (header, width)) in (0..).zip(HEADERS.into_iter().zip(COLUMN_WIDTHS)) {
        worksheet.write_string_with_format(0, column, header, &bold)?;
        worksheet.set_column_width(column, width)?;
    }
    for (row, translation) in (1..).zip(translations) {
        let texts = [&translation.key, &translation.message.pl, &translation.message.en];
        for (column, text) in (0..).zip(texts) {
            worksheet.write_string(row, column, text)?;
        }
    }
    workbook.save_to_buffer()
}

/// The rows below the header, without the blank ones.
pub fn read(file: &[u8]) -> Result<Vec<ImportedRow>, TranslationsError> {
    let mut workbook: Xlsx<_> =
        calamine::open_workbook_from_rs(Cursor::new(file)).map_err(|_| TranslationsError::ImportInvalidFile)?;
    let sheet = workbook
        .worksheet_range_at(0)
        .and_then(Result::ok)
        .ok_or(TranslationsError::ImportInvalidFile)?;
    if cells(&sheet, 0) != HEADERS {
        return Err(TranslationsError::ImportInvalidHeader {
            expected: HEADERS.join(", "),
        });
    }
    let last_row = sheet.end().map_or(0, |(row, _)| row);
    Ok((1..=last_row)
        .map(|row| {
            let [key, pl, en] = cells(&sheet, row);
            ImportedRow {
                number: row + 1,
                key,
                message: LocalizedText { pl, en },
            }
        })
        .filter(|row| {
            [&row.key, &row.message.pl, &row.message.en]
                .iter()
                .any(|text| !text.is_empty())
        })
        .collect())
}

fn cells(sheet: &Range<Data>, row: u32) -> [String; 3] {
    [0, 1, 2].map(|column| {
        sheet
            .get_value((row, column))
            .map_or_default(|cell| cell.to_string().trim().to_string())
    })
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use rust_xlsxwriter::Workbook;

    use super::{read, write};
    use crate::translations::domain::{ImportedRow, LocalizedText, Translation, TranslationsError};

    #[test]
    fn what_was_exported_reads_back() {
        let message = LocalizedText {
            pl: "Cześć {name}".to_string(),
            en: "Hi {name}".to_string(),
        };
        let translation = Translation::new("greeting".to_string(), message.clone(), Timestamp::UNIX_EPOCH);

        let file = write(&[translation]).unwrap();

        assert_eq!(
            read(&file),
            Ok(vec![ImportedRow {
                number: 2,
                key: "greeting".to_string(),
                message
            }])
        );
    }

    #[test]
    fn a_blank_row_is_skipped_and_a_number_is_a_text() {
        let mut workbook = Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.write_row(0, 0, ["key", "pl", "en"]).unwrap();
        sheet.write_row(2, 0, ["year", " 2026 "]).unwrap();
        sheet.write_number(2, 2, 2026).unwrap();

        assert_eq!(
            read(&workbook.save_to_buffer().unwrap()),
            Ok(vec![ImportedRow {
                number: 3,
                key: "year".to_string(),
                message: LocalizedText {
                    pl: "2026".to_string(),
                    en: "2026".to_string()
                }
            }])
        );
    }

    #[test]
    fn a_file_without_the_columns_or_that_is_no_spreadsheet_is_refused() {
        let mut workbook = Workbook::new();
        workbook.add_worksheet().write_row(0, 0, ["key", "pl"]).unwrap();

        assert_eq!(
            read(&workbook.save_to_buffer().unwrap()),
            Err(TranslationsError::ImportInvalidHeader {
                expected: "key, pl, en".to_string()
            })
        );
        assert_eq!(read(b"key;pl;en"), Err(TranslationsError::ImportInvalidFile));
    }
}
