//! Reading the mint table that the program is built with (`cluster::TABLE`).
//! The table decides which mints are Piggy SOL Gang, which number each has,
//! and what each becomes.

use {
    crate::cluster::{METADATA_BASE, TABLE},
    anchor_lang::prelude::*,
};

/// One row for each Piggy SOL Gang number, 1 to 10,000.
pub const ROWS: usize = 10_000;
/// A row starts with its piggy's mint.
pub const MINT_LEN: usize = 32;
/// The id of the art that the piggy becomes: zeros for a piggy without new
/// art.
pub const ART_LEN: usize = 10;
pub const ROW_LEN: usize = MINT_LEN + ART_LEN;

/// The table's row for one piggy.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    mint: &'static [u8],
    art: &'static [u8],
}

/// The row of the Piggy SOL Gang with `number`, or `None` when no piggy has
/// the number: the numbers are 1 to `ROWS`.
pub fn row(number: u16) -> Option<Row> {
    let index = usize::from(number).checked_sub(1)?;
    let start = index.checked_mul(ROW_LEN)?;
    let end = start.checked_add(ROW_LEN)?;
    let (mint, art) = TABLE.get(start..end)?.split_at_checked(MINT_LEN)?;
    Some(Row { mint, art })
}

impl Row {
    /// Whether `mint` is the piggy's mint.
    pub fn is(&self, mint: &Pubkey) -> bool {
        mint.as_ref() == self.mint
    }

    /// The id of the art that the piggy becomes, or `None` for a piggy
    /// without new art: such a piggy can be burned, and never upgraded.
    pub fn art(&self) -> Option<&'static [u8]> {
        self.art.iter().any(|byte| *byte != 0).then_some(self.art)
    }
}

/// The address of the metadata of the art `art`, which a new piggy carries:
/// `METADATA_BASE`, the art id in lowercase hex, and `.json`.
pub fn uri(art: &[u8]) -> String {
    let mut uri = String::from(METADATA_BASE);
    for byte in art {
        uri.push(hex_digit(byte / 16));
        uri.push(hex_digit(byte % 16));
    }
    uri.push_str(".json");
    uri
}

/// A value below 16 as its lowercase hex digit.
fn hex_digit(value: u8) -> char {
    // Neither sum passes `f`: the saturation is never reached.
    char::from(match value {
        0..=9 => b'0'.saturating_add(value),
        _ => b'a'.saturating_add(value.saturating_sub(10)),
    })
}

#[cfg(test)]
mod tests {
    use {super::*, std::collections::BTreeSet};

    /// The SHA-256 of `table/mainnet.bin`, which `scripts/table` prints. The
    /// table changes only with this line, in a pull request that says why.
    const TABLE_SHA256: &str = "ea4b3a963d3a027aada8809d1dc2de0a1de02c5c2c24ebd8b42ae12ca9a48c09";
    /// The SHA-256 of the art each mint becomes (docs/table.md has the
    /// recipe). The app pins the same value for its own mint map, so neither
    /// changes what a piggy becomes without the other.
    const ART_MAP_SHA256: &str = "6db409035402d9bfcee8d5f02557e148a6af4f84bf9a4df064059f2808517c04";
    /// How many of the 10,000 piggies have new art.
    const WITH_ART: usize = 9_921;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn sha256(bytes: &[u8]) -> String {
        hex(&solana_sha256_hasher::hash(bytes).to_bytes())
    }

    fn rows() -> impl Iterator<Item = (u16, Row)> {
        (1..=u16::try_from(ROWS).unwrap()).map(|number| (number, row(number).unwrap()))
    }

    #[test]
    fn the_table_is_the_pinned_one() {
        assert_eq!(TABLE.len(), ROWS * ROW_LEN);
        assert_eq!(sha256(&TABLE), TABLE_SHA256);
    }

    #[test]
    fn the_art_of_every_mint_is_the_pinned_one() {
        let mut lines: Vec<String> = rows()
            .filter_map(|(_, row)| {
                let mint = Pubkey::try_from(row.mint).unwrap();
                Some(format!("{mint} {}\n", hex(row.art()?)))
            })
            .collect();
        assert_eq!(lines.len(), WITH_ART);
        lines.sort_unstable();
        assert_eq!(sha256(lines.concat().as_bytes()), ART_MAP_SHA256);
    }

    #[test]
    fn every_mint_and_every_art_is_in_the_table_once() {
        let mints: BTreeSet<&[u8]> = rows().map(|(_, row)| row.mint).collect();
        assert_eq!(mints.len(), ROWS);
        let arts: BTreeSet<&[u8]> = rows().filter_map(|(_, row)| row.art()).collect();
        assert_eq!(arts.len(), WITH_ART);
        // A row without art is ten zero bytes, and nothing else reads as none.
        let without: Vec<u16> = rows()
            .filter(|(_, row)| row.art().is_none())
            .map(|(number, _)| number)
            .collect();
        assert_eq!(without.len(), ROWS - WITH_ART);
        for number in without {
            assert_eq!(row(number).unwrap().art, [0; ART_LEN]);
        }
    }

    #[test]
    fn a_number_outside_the_table_has_no_row() {
        assert!(row(0).is_none());
        assert!(row(1).is_some());
        assert!(row(10_000).is_some());
        assert!(row(10_001).is_none());
        assert!(row(u16::MAX).is_none());
    }

    #[test]
    fn a_row_is_its_numbers_mint_and_art() {
        // The table's first and last rows, and one of the piggies without
        // art, as table/mainnet.csv has them.
        let first = row(1).unwrap();
        let mint = pubkey!("4rrfNiudjPsG8nyQxnG9z5V7dxJ3L9Xw6s3YVhg2bSLK");
        assert!(first.is(&mint));
        assert_eq!(hex(first.art().unwrap()), "0154c7a7c07a0c4efaa8");
        assert!(!row(2).unwrap().is(&mint));

        let last = row(10_000).unwrap();
        assert!(last.is(&pubkey!("Bzmt6dLBoyukCs1ysoENF95iWCXQ6Hd4SdZKutFTcVy5")));
        assert_eq!(hex(last.art().unwrap()), "6ac84ac9162c583387c6");

        let without_art = row(804).unwrap();
        assert!(without_art.is(&pubkey!("4oU7CaHfLCkxENicTLLXW91HxaszhK8369MrP4puQtgV")));
        assert!(without_art.art().is_none());
    }

    #[test]
    fn the_uri_is_the_base_the_art_in_hex_and_json() {
        assert_eq!(
            uri(row(1).unwrap().art().unwrap()),
            "https://assets.piggygang.net/piggy-gang/json/0154c7a7c07a0c4efaa8.json"
        );
        assert_eq!(
            uri(&[0x00, 0x09, 0x0a, 0x0f, 0x10, 0x9a, 0xaf, 0xf0, 0xfe, 0xff]),
            format!("{METADATA_BASE}00090a0f109aaff0feff.json")
        );
        // Every digit, each way round.
        for value in 0..=u8::MAX {
            assert_eq!(uri(&[value]), format!("{METADATA_BASE}{value:02x}.json"));
        }
    }
}
