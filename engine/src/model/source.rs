#[derive(Debug, Clone)]
pub struct Document {
    pub path: String,
    pub top: String,
    pub class: String,
    pub sha256: String,
    pub bytes: u64,
    pub words: u64,
    pub nspans: u64,
}

#[derive(Debug, Clone)]
pub struct Span {
    pub doc_path: String,
    pub start_char: u64,
    pub end_char: u64,
    pub start_line: u64,
    pub end_line: u64,
}
