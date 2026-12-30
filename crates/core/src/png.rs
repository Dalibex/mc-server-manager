//! The parts of a PNG file that the app needs.

/// The signature, and the length and the name of the header that always comes first.
pub const START: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";
/// The end of the header: its name, 13 bytes and a checksum.
const HEADER_END: usize = 8 + 4 + 4 + 13 + 4;
/// A standard note about the program that made the file.
const NOTE: &[u8] = b"tEXtSoftware\0MC Server Manager";

/// The width and the height, or nothing if it is not a PNG file.
pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    let (width, rest) = bytes.strip_prefix(START)?.split_first_chunk()?;
    let height = rest.first_chunk()?;
    Some((u32::from_be_bytes(*width), u32::from_be_bytes(*height)))
}

/// Writes in the file that this app made it.
pub fn sign(bytes: &[u8]) -> Option<Vec<u8>> {
    let (header, rest) = bytes.split_at_checked(HEADER_END)?;
    let length = u32::try_from(NOTE.len() - 4).ok()?.to_be_bytes();
    let checksum = checksum(NOTE).to_be_bytes();
    Some([header, &length, NOTE, &checksum, rest].concat())
}

pub fn is_signed(bytes: &[u8]) -> bool {
    bytes
        .get(HEADER_END + 4..)
        .is_some_and(|rest| rest.starts_with(NOTE))
}

/// The CRC-32 of the PNG format, without a table: the texts are short.
fn checksum(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ (0xedb8_8320 * (sum & 1))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_a_file_without_breaking_it() {
        // The checksum of an empty last part, which every PNG file has at its end
        assert_eq!(checksum(b"IEND"), 0xae42_6082);

        let end = b"\0\0\0\0IEND\xae\x42\x60\x82";
        let file = [
            START,
            &[0, 0, 0, 64, 0, 0, 0, 64, 8, 6, 0, 0, 0],
            &[1; 4],
            end,
        ]
        .concat();
        let signed = sign(&file).unwrap();
        assert!(is_signed(&signed) && !is_signed(&file));
        assert_eq!(size(&signed), Some((64, 64)));
        assert!(signed.ends_with(end));
        assert_eq!(signed.len(), file.len() + 12 + NOTE.len() - 4);
        assert_eq!(sign(b"short"), None);
    }
}
