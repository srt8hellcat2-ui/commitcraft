#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LfsMeta {
    pub oid: String,
    pub size: u64,
}

pub fn is_lfs_pointer(bytes: &[u8]) -> bool {
    parse_lfs_pointer(bytes).is_some()
}

pub fn parse_lfs_pointer(bytes: &[u8]) -> Option<LfsMeta> {
    if bytes.len() > 1024 {
        return None;
    }
    let mut lines = std::str::from_utf8(bytes).ok()?.lines();
    if lines.next()? != "version https://git-lfs.github.com/spec/v1" {
        return None;
    }
    let mut oid = lines.next()?;
    while oid.starts_with("ext-") {
        oid = lines.next()?;
    }
    let oid = oid.strip_prefix("oid sha256:")?;
    let size = lines.next()?.strip_prefix("size ")?.parse().ok()?;
    if oid.len() != 64
        || !oid.bytes().all(|byte| byte.is_ascii_hexdigit())
        || lines.next().is_some()
    {
        return None;
    }
    Some(LfsMeta {
        oid: oid.into(),
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OID: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn parses_pointer() {
        let pointer =
            format!("version https://git-lfs.github.com/spec/v1\noid sha256:{OID}\nsize 123\n");
        assert_eq!(
            parse_lfs_pointer(pointer.as_bytes()),
            Some(LfsMeta {
                oid: OID.into(),
                size: 123
            })
        );
    }

    #[test]
    fn rejects_invalid_hash_and_size() {
        let prefix = "version https://git-lfs.github.com/spec/v1";
        assert!(!is_lfs_pointer(
            format!("{prefix}\noid sha256:abc\nsize 0").as_bytes()
        ));
        assert!(!is_lfs_pointer(
            format!("{prefix}\noid sha256:{OID}\nsize -1").as_bytes()
        ));
    }

    #[test]
    fn rejects_ordinary_and_truncated_files() {
        assert!(!is_lfs_pointer(b"ordinary text"));
        assert!(!is_lfs_pointer(
            b"version https://git-lfs.github.com/spec/v1"
        ));
    }
}
