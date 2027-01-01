//! The releases before 1.18.1. Their files do not say anywhere which version they are.

use std::{fs, path::Path};

use crate::version::numbers;

/// The size of each server file of Mojang, which no other release has. A file with changes, such as
/// the one of a loader, has another size.
const SIZES: [(&str, u64); 66] = [
    ("1.2.5", 1_408_470),
    ("1.3.1", 1_799_890),
    ("1.3.2", 1_801_710),
    ("1.4.2", 2_018_455),
    ("1.4.4", 2_047_928),
    ("1.4.5", 2_047_972),
    ("1.4.6", 2_061_647),
    ("1.4.7", 2_061_638),
    ("1.5.1", 2_360_013),
    ("1.5.2", 2_360_903),
    ("1.6.1", 6_132_004),
    ("1.6.2", 6_134_331),
    ("1.6.4", 6_146_738),
    ("1.7.2", 9_163_955),
    ("1.7.3", 9_170_432),
    ("1.7.4", 9_170_551),
    ("1.7.5", 9_173_673),
    ("1.7.6", 9_482_170),
    ("1.7.7", 9_482_631),
    ("1.7.8", 9_606_088),
    ("1.7.9", 9_604_581),
    ("1.7.10", 9_605_030),
    ("1.8", 10_375_504),
    ("1.8.1", 7_903_505),
    ("1.8.2", 9_778_127),
    ("1.8.3", 9_778_206),
    ("1.8.4", 9_779_346),
    ("1.8.5", 9_781_878),
    ("1.8.6", 9_780_573),
    ("1.8.7", 9_780_646),
    ("1.8.8", 8_322_852),
    ("1.8.9", 8_320_755),
    ("1.9", 8_848_015),
    ("1.9.1", 8_848_010),
    ("1.9.2", 8_848_002),
    ("1.9.3", 9_399_056),
    ("1.9.4", 9_399_053),
    ("1.10", 9_459_395),
    ("1.10.1", 9_459_770),
    ("1.10.2", 9_459_897),
    ("1.11", 9_713_666),
    ("1.11.1", 9_720_769),
    ("1.11.2", 9_720_835),
    ("1.12", 30_202_458),
    ("1.12.1", 30_221_337),
    ("1.12.2", 30_222_121),
    ("1.13", 32_649_675),
    ("1.13.1", 33_832_589),
    ("1.13.2", 33_835_116),
    ("1.14", 35_914_001),
    ("1.14.1", 35_927_691),
    ("1.14.2", 35_932_967),
    ("1.14.3", 35_952_401),
    ("1.14.4", 35_958_734),
    ("1.15", 36_164_465),
    ("1.15.1", 36_164_938),
    ("1.15.2", 36_175_593),
    ("1.16", 37_968_865),
    ("1.16.1", 37_968_964),
    ("1.16.2", 37_942_337),
    ("1.16.3", 37_942_656),
    ("1.16.4", 37_961_464),
    ("1.16.5", 37_962_360),
    ("1.17", 43_621_201),
    ("1.17.1", 43_626_592),
    ("1.18", 46_323_386),
];

/// Whether the version is from before the game had a folder with its name.
pub fn is_old(version: &str) -> bool {
    // A test version such as `24w14a` begins with the year
    numbers(version)[..] < [1, 18][..]
}

/// The release that has a server file of this size.
pub fn with_size(size: u64) -> Option<&'static str> {
    let mut found = SIZES.iter().filter(|(_, own)| *own == size);
    found.next().map(|(version, _)| *version)
}

/// The release that a file is, if Mojang made it and nobody has changed it.
pub fn version_of(jar: &Path) -> Option<&'static str> {
    with_size(fs::metadata(jar).ok()?.len())
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use super::*;

    #[test]
    fn tells_the_version_of_a_file_of_mojang() {
        let folder = tempfile::tempdir().unwrap();
        let jar = folder.path().join("server.jar");
        assert_eq!(version_of(&jar), None);
        let file = File::create(&jar).unwrap();
        file.set_len(30_222_121).unwrap();
        assert_eq!(version_of(&jar), Some("1.12.2"));
        // A loader changes the file
        file.set_len(30_222_122).unwrap();
        assert_eq!(version_of(&jar), None);
    }

    #[test]
    fn each_size_is_of_one_version() {
        let sizes: std::collections::HashSet<_> = SIZES.iter().map(|(_, size)| size).collect();
        assert_eq!(sizes.len(), SIZES.len());
    }
}
