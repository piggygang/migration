//! The mint table: one row for each Piggy SOL Gang number, with the mint that
//! has the number and the art it becomes. The CSV is the copy people read,
//! and the bytes are what the program is built with.

use {
    crate::Result,
    solana_pubkey::Pubkey,
    std::{collections::BTreeSet, fmt::Write as _, str::FromStr},
};

/// One row per number, 1 to 10,000: the rows of the program's table, some of
/// which are empty on devnet.
pub const ROWS: usize = 10_000;
/// A row's art id: ten bytes, written as twenty hex digits.
pub const ART_LEN: usize = 10;
/// A row in the program: the mint's 32 bytes, then the art id's ten.
pub const ROW_LEN: usize = 32 + ART_LEN;
/// The first line of the CSV.
pub const CSV_HEADER: &str = "number,mint,art";

/// A piggy's art id. No piggy's is all zeros: in the program that is a row
/// without art.
pub type Art = [u8; ART_LEN];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The piggy's number, which its on-chain name has after a `#`.
    pub number: u16,
    pub mint: Pubkey,
    /// What the piggy becomes, or `None` for a piggy that has no new art.
    pub art: Option<Art>,
}

/// The rows of a table, in the order of their numbers, checked: no number, no
/// mint and no art id twice. Mainnet's has every number (`whole`), and
/// devnet's has the test piggies' alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table(Vec<Row>);

impl Table {
    pub fn new(mut rows: Vec<Row>) -> Result<Self> {
        rows.sort_by_key(|row| row.number);
        let (mut mints, mut arts) = (BTreeSet::new(), BTreeSet::new());
        let mut last = 0;
        for row in &rows {
            if row.number == 0 || usize::from(row.number) > ROWS {
                return Err(
                    format!("the number {}: the numbers are 1 to {ROWS}", row.number).into(),
                );
            }
            if row.number == last {
                return Err(format!("the number {last} has two rows").into());
            }
            last = row.number;
            if row.mint == Pubkey::default() {
                return Err(format!(
                    "#{} has a mint of zeros, which is how a row says it has none",
                    row.number
                )
                .into());
            }
            if !mints.insert(row.mint) {
                return Err(format!("the mint {} has two numbers", row.mint).into());
            }
            if let Some(art) = row.art {
                if art == [0; ART_LEN] {
                    return Err(format!(
                        "#{} has an art id of zeros, which is how a row says it has none",
                        row.number
                    )
                    .into());
                }
                if !arts.insert(art) {
                    return Err(format!("two piggies become the art {}", hex(&art)).into());
                }
            }
        }
        Ok(Self(rows))
    }

    /// The table, once it has a row for every number, as mainnet's has.
    pub fn whole(self) -> Result<Self> {
        // No number is twice, and each is 1 to `ROWS`.
        if self.0.len() != ROWS {
            return Err(format!("{} rows: a whole table has {ROWS}", self.0.len()).into());
        }
        Ok(self)
    }

    pub fn rows(&self) -> &[Row] {
        &self.0
    }

    /// How many rows have art.
    pub fn with_art(&self) -> usize {
        self.0.iter().filter(|row| row.art.is_some()).count()
    }

    /// The table as people read it: a header, then `number,mint,art` for each
    /// number, with nothing after the second comma for a piggy without art.
    pub fn to_csv(&self) -> String {
        let mut csv = format!("{CSV_HEADER}\n");
        for row in &self.0 {
            let art = row.art.as_ref().map(|art| hex(art)).unwrap_or_default();
            // Writing to a `String` doesn't fail.
            let _ = writeln!(csv, "{},{},{art}", row.number, row.mint);
        }
        csv
    }

    pub fn from_csv(csv: &str) -> Result<Self> {
        let mut lines = csv.lines();
        if lines.next() != Some(CSV_HEADER) {
            return Err(format!("the first line isn't `{CSV_HEADER}`").into());
        }
        let rows = lines
            .enumerate()
            .map(|(index, line)| {
                // The header is line 1.
                parse_row(line).map_err(|err| format!("line {}: {err}", index + 2))
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Self::new(rows)
    }

    /// The table as the program is built with it: `ROW_LEN` bytes for each
    /// number, the mint and then the art id, which is zeros where there is
    /// none. A number without a row is zeros throughout.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut rows = self.0.iter().peekable();
        let mut bytes = Vec::with_capacity(ROWS * ROW_LEN);
        for number in 1..=ROWS {
            match rows.next_if(|row| usize::from(row.number) == number) {
                Some(row) => {
                    bytes.extend_from_slice(row.mint.as_ref());
                    bytes.extend_from_slice(&row.art.unwrap_or_default());
                }
                None => bytes.extend_from_slice(&[0; ROW_LEN]),
            }
        }
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != ROWS * ROW_LEN {
            return Err(format!(
                "{} bytes: a table has {ROWS} rows of {ROW_LEN}",
                bytes.len()
            )
            .into());
        }
        let rows = bytes
            .chunks_exact(ROW_LEN)
            .zip(1_u16..)
            .filter(|(row, _)| row.iter().any(|byte| *byte != 0))
            .map(|(row, number)| {
                let (mint, art) = row.split_at(32);
                let mint = Pubkey::try_from(mint).map_err(|err| err.to_string())?;
                let art = Art::try_from(art).map_err(|err| err.to_string())?;
                Ok(Row {
                    number,
                    mint,
                    art: (art != [0; ART_LEN]).then_some(art),
                })
            })
            .collect::<std::result::Result<Vec<_>, String>>()?;
        Self::new(rows)
    }

    /// The SHA-256 of the bytes the program is built with, which its tests
    /// pin.
    pub fn sha256(&self) -> String {
        hex(&solana_sha256_hasher::hash(&self.to_bytes()).to_bytes())
    }

    /// The SHA-256 of the art each mint becomes, in a form that the app can
    /// make from its own mint map: a line `mint art` for every mint that has
    /// art, ordered by the mint's address as text, each ended by a newline.
    /// The program's tests and the app's pin the same value, so neither can
    /// change what a piggy becomes without the other.
    pub fn art_map_sha256(&self) -> String {
        let mut lines: Vec<String> = self
            .0
            .iter()
            .filter_map(|row| Some(format!("{} {}\n", row.mint, hex(&row.art?))))
            .collect();
        lines.sort_unstable();
        hex(&solana_sha256_hasher::hash(lines.concat().as_bytes()).to_bytes())
    }
}

fn parse_row(line: &str) -> std::result::Result<Row, String> {
    let fields: Vec<&str> = line.split(',').collect();
    let [number, mint, art] = fields[..] else {
        return Err(format!("{} fields, not 3", fields.len()));
    };
    // `u16::from_str` takes a sign and leading zeros: the CSV has neither.
    let parsed: u16 = number
        .parse()
        .map_err(|_| format!("`{number}` isn't a number"))?;
    if parsed.to_string() != number {
        return Err(format!("`{number}` isn't written as {parsed}"));
    }
    let parsed_mint = Pubkey::from_str(mint).map_err(|_| format!("`{mint}` isn't an address"))?;
    if parsed_mint.to_string() != mint {
        return Err(format!("`{mint}` isn't written as {parsed_mint}"));
    }
    let art = match art {
        "" => None,
        art => Some(parse_art(art)?),
    };
    Ok(Row {
        number: parsed,
        mint: parsed_mint,
        art,
    })
}

/// An art id from its twenty lowercase hex digits.
pub fn parse_art(text: &str) -> std::result::Result<Art, String> {
    let digits = text.as_bytes();
    if digits.len() != 2 * ART_LEN {
        return Err(format!(
            "the art id `{text}` isn't {} hex digits",
            2 * ART_LEN
        ));
    }
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(format!("the art id `{text}` isn't lowercase hex")),
    };
    let mut art = [0; ART_LEN];
    for (byte, pair) in art.iter_mut().zip(digits.chunks_exact(2)) {
        *byte = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Ok(art)
}

/// Bytes as lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table of made-up mints, in which every number below `ROWS` has art.
    fn rows() -> Vec<Row> {
        (1..=u16::try_from(ROWS).unwrap())
            .map(|number| {
                let mut mint = [7; 32];
                mint[..2].copy_from_slice(&number.to_le_bytes());
                let mut art = [9; ART_LEN];
                art[..2].copy_from_slice(&number.to_le_bytes());
                Row {
                    number,
                    mint: Pubkey::new_from_array(mint),
                    art: (usize::from(number) != ROWS).then_some(art),
                }
            })
            .collect()
    }

    #[test]
    fn a_table_survives_its_csv_and_its_bytes() {
        let table = Table::new(rows()).unwrap();
        assert_eq!(table.with_art(), ROWS - 1);
        assert_eq!(Table::from_csv(&table.to_csv()).unwrap(), table);
        let bytes = table.to_bytes();
        assert_eq!(bytes.len(), ROWS * ROW_LEN);
        assert_eq!(Table::from_bytes(&bytes).unwrap(), table);
        // The last row has no art: its ten bytes are zeros, and its CSV line
        // ends at the comma.
        assert_eq!(bytes[bytes.len() - ART_LEN..], [0; ART_LEN]);
        assert!(table.to_csv().ends_with(",\n"));
    }

    /// Devnet's table has the test piggies' numbers alone: every other row of
    /// the program's bytes is zeros, and reads back as no row.
    #[test]
    fn a_number_without_a_piggy_is_a_row_of_zeros() {
        let some: Vec<Row> = rows()
            .into_iter()
            .filter(|row| [2, 3, 9_999].contains(&row.number))
            .collect();
        let table = Table::new(some).unwrap();
        let bytes = table.to_bytes();
        assert_eq!(bytes.len(), ROWS * ROW_LEN);
        assert_eq!(bytes[..ROW_LEN], [0; ROW_LEN]);
        assert_eq!(bytes[ROW_LEN..ROW_LEN + 32], *table.rows()[0].mint.as_ref());
        assert_eq!(Table::from_bytes(&bytes).unwrap(), table);
        assert_eq!(Table::from_csv(&table.to_csv()).unwrap(), table);

        // An art id without a mint is no row, and no empty one either.
        let mut stray = bytes;
        stray[ROW_LEN - 1] = 1;
        assert!(Table::from_bytes(&stray).is_err());
    }

    #[test]
    fn the_rows_come_in_the_order_of_their_numbers() {
        let mut shuffled = rows();
        shuffled.reverse();
        assert_eq!(Table::new(shuffled).unwrap(), Table::new(rows()).unwrap());
    }

    #[test]
    fn a_table_has_every_number_mint_and_art_once() {
        assert!(Table::new(rows()).unwrap().whole().is_ok());
        let mut short = rows();
        short.pop();
        assert!(Table::new(short).unwrap().whole().is_err());

        for outside in [0, 10_001] {
            let mut strange = rows();
            strange[0].number = outside;
            assert!(Table::new(strange).is_err(), "{outside}");
        }

        let mut zero_mint = rows();
        zero_mint[0].mint = Pubkey::default();
        assert!(Table::new(zero_mint).is_err());

        let mut repeated_number = rows();
        repeated_number[1].number = 1;
        assert!(Table::new(repeated_number).is_err());

        let mut repeated_mint = rows();
        repeated_mint[1].mint = repeated_mint[0].mint;
        assert!(Table::new(repeated_mint).is_err());

        let mut repeated_art = rows();
        repeated_art[1].art = repeated_art[0].art;
        assert!(Table::new(repeated_art).is_err());

        let mut zero_art = rows();
        zero_art[0].art = Some([0; ART_LEN]);
        assert!(Table::new(zero_art).is_err());
    }

    #[test]
    fn a_csv_row_is_written_one_way() {
        let mint = Pubkey::new_from_array([7; 32]);
        let row = |line: &str| parse_row(line);
        assert!(row(&format!("1,{mint},000102030405060708ff")).is_ok());
        assert!(row(&format!("1,{mint},")).unwrap().art.is_none());
        for line in [
            format!("01,{mint},000102030405060708ff"),
            format!("+1,{mint},000102030405060708ff"),
            format!("1,{mint},000102030405060708FF"),
            format!("1,{mint},0001020304050607"),
            format!("1,{mint}"),
            format!("1,{mint},000102030405060708ff,"),
            "1,not-an-address,000102030405060708ff".to_owned(),
        ] {
            assert!(row(&line).is_err(), "{line}");
        }
    }

    #[test]
    fn the_art_hash_is_of_the_sorted_lines() {
        let table = Table::new(rows()).unwrap();
        let mut lines: Vec<String> = table
            .rows()
            .iter()
            .filter_map(|row| Some(format!("{} {}\n", row.mint, hex(&row.art?))))
            .collect();
        lines.sort();
        let expected = hex(&solana_sha256_hasher::hash(lines.concat().as_bytes()).to_bytes());
        assert_eq!(table.art_map_sha256(), expected);
        // The mints' text order isn't the numbers' order.
        let unsorted: String = table
            .rows()
            .iter()
            .filter_map(|row| Some(format!("{} {}\n", row.mint, hex(&row.art?))))
            .collect();
        assert_ne!(lines.concat(), unsorted);
    }
}
