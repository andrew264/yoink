use std::path::Path;

pub enum Strategy {
    JavaScript { jsx: bool },
    Css,
    Html,
    Prisma,
    None,
}

pub fn strategy(path: &Path) -> Strategy {
    // Use the same detection as Markdown language tags, including case handling.
    match crate::language::get_language_tag(path) {
        "javascript" | "typescript" => Strategy::JavaScript { jsx: false },
        "jsx" | "tsx" => Strategy::JavaScript { jsx: true },
        "css" => Strategy::Css,
        "html" => Strategy::Html,
        "prisma" => Strategy::Prisma,
        _ => Strategy::None,
    }
}
