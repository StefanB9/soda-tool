//! The countries with a fulfilment centre.

/// A country with a fulfilment centre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Country {
    /// Belgium.
    Be,
    /// Czechia.
    Cz,
    /// Germany.
    De,
    /// Spain.
    Es,
    /// France.
    Fr,
    /// Great Britain.
    Gb,
    /// Hungary.
    Hu,
    /// Italy.
    It,
    /// The Netherlands.
    Nl,
    /// Poland.
    Pl,
    /// Slovakia.
    Sk,
}

impl Country {
    /// Every country, by code.
    pub const ALL: [Self; 11] = [
        Self::Be,
        Self::Cz,
        Self::De,
        Self::Es,
        Self::Fr,
        Self::Gb,
        Self::Hu,
        Self::It,
        Self::Nl,
        Self::Pl,
        Self::Sk,
    ];

    /// The two-letter code.
    pub fn code(self) -> &'static str {
        match self {
            Self::Be => "BE",
            Self::Cz => "CZ",
            Self::De => "DE",
            Self::Es => "ES",
            Self::Fr => "FR",
            Self::Gb => "GB",
            Self::Hu => "HU",
            Self::It => "IT",
            Self::Nl => "NL",
            Self::Pl => "PL",
            Self::Sk => "SK",
        }
    }

    /// The English names in use, in lower case.
    fn names(self) -> &'static [&'static str] {
        match self {
            Self::Be => &["belgium"],
            Self::Cz => &["czech republic", "czech", "czechia"],
            Self::De => &["germany"],
            Self::Es => &["spain"],
            Self::Fr => &["france"],
            Self::Gb => &["great britain"],
            Self::Hu => &["hungary"],
            Self::It => &["italy"],
            Self::Nl => &["netherlands"],
            Self::Pl => &["poland"],
            Self::Sk => &["slovakia"],
        }
    }

    /// Reads a code such as "CZ".
    pub fn from_code(code: &str) -> Option<Self> {
        let code = code.trim();
        Self::ALL
            .into_iter()
            .find(|country| country.code().eq_ignore_ascii_case(code))
    }

    /// Reads a text that ends with an English name, such as
    /// "Fulfilment centre(s) Czech Republic".
    pub fn from_name(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        Self::ALL
            .into_iter()
            .find(|country| country.names().iter().any(|name| text.ends_with(name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_country_reads_its_own_code() {
        for country in Country::ALL {
            assert_eq!(Country::from_code(country.code()), Some(country));
        }
        assert_eq!(Country::from_code(" cz "), Some(Country::Cz));
        assert_eq!(Country::from_code("AT"), None);
        assert_eq!(Country::from_code(""), None);
    }

    #[test]
    fn test_country_reads_names_at_the_end() {
        for (text, country) in [
            ("Fulfilment centre(s) Czech Republic", Some(Country::Cz)),
            ("Fulfilment centre(s) Czech", Some(Country::Cz)),
            ("Fulfilment centre(s) Great Britain ", Some(Country::Gb)),
            ("netherlands", Some(Country::Nl)),
            ("Fulfilment centre(s) Austria", None),
            ("", None),
        ] {
            assert_eq!(Country::from_name(text), country, "{text}");
        }
    }
}
