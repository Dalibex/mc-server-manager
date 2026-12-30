/// The numbers of a version or of a file name, to compare them: 1.21.10 is newer than 1.21.9.
pub fn numbers(text: &str) -> Vec<u64> {
    text.split(|letter: char| !letter.is_ascii_digit())
        .filter_map(|number| number.parse().ok())
        .collect()
}
