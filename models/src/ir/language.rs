#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Java,
    Python,
    Go,
    JavaScript,
}

impl Language {
    pub const ALL: [Self; 4] = [Self::Java, Self::Python, Self::Go, Self::JavaScript];
}
