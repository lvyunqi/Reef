//! Language profile selection.
//!
//! A build selects one explicit profile for the whole invocation. The M1
//! profile is the frozen slice described by `docs/spec/`; the M2 profile is
//! the edition proposed by [RFC 0008](../../docs/rfcs/0008-m2-library-and-client.md).
//! Both profiles share the parser and checker until an M2 rule with its own
//! recorded decision changes that stage, so selecting a profile currently
//! changes no diagnostic or output.

/// The language profile a build runs under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    /// The frozen M1 slice; the default when no `--edition` option is given.
    M1,
    /// The M2 profile selected by `--edition=m2`.
    M2,
}

impl Edition {
    /// The value that names this profile on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Edition::M1 => "m1",
            Edition::M2 => "m2",
        }
    }

    /// Parses an `--edition` option value: `m1` or `m2`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "m1" => Some(Edition::M1),
            "m2" => Some(Edition::M2),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edition_names_and_values_agree() {
        assert_eq!(Edition::parse("m1"), Some(Edition::M1));
        assert_eq!(Edition::parse("m2"), Some(Edition::M2));
        assert_eq!(Edition::parse("m3"), None);
        assert_eq!(Edition::parse("M1"), None);
        assert_eq!(Edition::parse(""), None);
        assert_eq!(Edition::M1.name(), "m1");
        assert_eq!(Edition::M2.name(), "m2");
    }
}
