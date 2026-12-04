//! SET-04 §8.1：与 MSI ProductVersion 无损对应的稳定版三段版本。

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version(u8, u8, u16);

impl Version {
    /// 解析规范的三段十进制版本；不接受 tag 前缀、预发布或构建元数据。
    pub(crate) const fn parse(value: &str) -> Option<Self> {
        let mut parts = [0u16; 3];
        let (mut segment, mut digits) = (0, 0);
        let bytes = value.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            let byte = bytes[index];
            if byte == b'.' {
                if digits == 0 || segment == 2 {
                    return None;
                }
                segment += 1;
                digits = 0;
            } else if byte >= b'0' && byte <= b'9' {
                if digits != 0 && parts[segment] == 0 {
                    return None;
                }
                let next = parts[segment] as u32 * 10 + (byte - b'0') as u32;
                if next > if segment == 2 { 65535 } else { 255 } {
                    return None;
                }
                parts[segment] = next as u16;
                digits += 1;
            } else {
                return None;
            }
            index += 1;
        }
        if segment == 2 && digits != 0 {
            Some(Self(parts[0] as u8, parts[1] as u8, parts[2]))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Version;

    #[test]
    fn test_version_bounds_and_numeric_order() {
        assert_eq!(Version::parse("0.0.0"), Some(Version(0, 0, 0)));
        assert_eq!(
            Version::parse("255.255.65535"),
            Some(Version(255, 255, 65535))
        );
        assert!(Version::parse("1.10.0").unwrap() > Version::parse("1.9.65535").unwrap());
        assert!(Version::parse("2.0.0").unwrap() > Version::parse("1.255.65535").unwrap());
        assert_eq!(Version::parse("1.2.10"), Version::parse("1.2.10"));
    }

    #[test]
    fn test_version_rejects_noncanonical_parts_and_out_of_range_values() {
        for invalid in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1..3",
            ".2.3",
            "1.2.",
            "01.2.3",
            "1.00.3",
            "1.2.03",
            "256.0.0",
            "0.256.0",
            "0.0.65536",
            "1.2.9999999999999",
            "1.2.-3",
            "1.2.3-rc.1",
            "1.2.3+build",
            "v1.2.3",
            "1.2.3 ",
            " 1.2.3",
            "1.２.3",
        ] {
            assert_eq!(Version::parse(invalid), None, "{invalid}");
        }
    }
}
