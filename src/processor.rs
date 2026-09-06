use crate::cli::YoinkOptions;
use content_inspector::{ContentType, inspect};
use ignore::WalkBuilder;
use ignore::overrides::OverrideBuilder;
use std::fmt::Write;
use std::fs;
use std::path::Path;

enum SkipReason {
    TooLarge(u64),
    Binary,
    ReadError(String),
}

pub fn process_codebase(options: YoinkOptions) {
    let base_path = Path::new(&options.path);
    let mut builder = WalkBuilder::new(base_path);

    builder.max_depth(options.depth);

    let mut ex_builder = OverrideBuilder::new(base_path);
    let mut has_excludes = false;

    // Process Exclusions
    for ex in &options.exclude {
        let pattern = if ex.starts_with('!') {
            ex.clone()
        } else {
            format!("!{}", ex)
        };
        if let Err(e) = ex_builder.add(&pattern) {
            eprintln!("Warning: Invalid exclude pattern '{}': {}", ex, e);
        } else {
            has_excludes = true;
        }
    }

    let ex_matcher = if has_excludes {
        ex_builder.build().ok()
    } else {
        None
    };

    let include_hidden: Vec<String> = options
        .include_hidden
        .iter()
        .map(|s| s.replace('\\', "/").trim_end_matches('/').to_string())
        .collect();
    let has_include_hidden = !include_hidden.is_empty();

    if has_include_hidden {
        builder.hidden(false);
    } else {
        builder.hidden(true);
    }

    let closure_base_path = base_path.to_path_buf();

    builder.filter_entry(move |entry| {
        let rel_path = entry
            .path()
            .strip_prefix(&closure_base_path)
            .unwrap_or(entry.path());

        let rel_str = rel_path.to_string_lossy().replace('\\', "/");
        let rel_str = rel_str.trim_matches('/');

        if rel_str.is_empty() {
            return true;
        } // Allow root

        let is_hidden = rel_path.components().any(|comp| {
            let name = comp.as_os_str().to_string_lossy();
            name.starts_with('.') && name != "." && name != ".."
        });

        let is_overridden = has_include_hidden
            && include_hidden.iter().any(|h| {
                rel_str == *h
                    || rel_str.starts_with(&format!("{}/", h))
                    || h.starts_with(&format!("{}/", rel_str))
            });

        if is_hidden && !is_overridden {
            return false;
        }

        if !is_overridden {
            if let Some(ref matcher) = ex_matcher {
                let mut is_excluded = false;
                for ancestor in rel_path.ancestors() {
                    if ancestor.as_os_str().is_empty() || ancestor == Path::new(".") {
                        continue;
                    }
                    let full_ancestor = closure_base_path.join(ancestor);
                    let is_dir = if ancestor == rel_path {
                        entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false)
                    } else {
                        true
                    };
                    if matches!(
                        matcher.matched(&full_ancestor, is_dir),
                        ignore::Match::Ignore(_)
                    ) {
                        is_excluded = true;
                        break;
                    }
                }
                if is_excluded {
                    return false;
                }
            }
        }

        true
    });

    let mut has_includes = false;
    let mut inc_builder = OverrideBuilder::new(base_path);
    for inc in &options.include_only {
        if let Err(e) = inc_builder.add(inc) {
            eprintln!("Warning: Invalid include pattern '{}': {}", inc, e);
        } else {
            has_includes = true;
            let _ = inc_builder.add(&format!("{}/**", inc.trim_end_matches('/')));
        }
    }
    let inc_matcher = if has_includes {
        inc_builder.build().ok()
    } else {
        None
    };

    let mut output_buffer = String::new();
    let mut file_count = 0;
    let mut skipped: Vec<(String, SkipReason)> = Vec::new();

    // Processing Output
    for result in builder.build() {
        let entry = match result {
            Ok(entry) => entry,
            Err(err) => {
                eprintln!("Warning: Failed to read entry - {}", err);
                continue;
            }
        };

        let path = entry.path();
        if path.is_file() {
            if let Some(ref matcher) = inc_matcher
                && !matches!(matcher.matched(path, false), ignore::Match::Whitelist(_))
            {
                continue;
            }

            let display_path = path.strip_prefix(base_path).unwrap_or(path);
            let path_str = if display_path.as_os_str().is_empty() {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            } else {
                display_path.to_string_lossy().replace('\\', "/")
            };

            // Size Check
            if let Ok(meta) = entry.metadata()
                && meta.len() > options.max_file_size as u64
            {
                skipped.push((path_str, SkipReason::TooLarge(meta.len())));
                continue;
            }

            // Read Check
            let buffer = match fs::read(path) {
                Ok(b) => b,
                Err(e) => {
                    skipped.push((path_str, SkipReason::ReadError(e.to_string())));
                    continue;
                }
            };

            // Binary Check
            if inspect(&buffer) == ContentType::BINARY {
                skipped.push((path_str, SkipReason::Binary));
                continue;
            }

            let content = String::from_utf8_lossy(&buffer).replace('\0', "");
            let lang_tag = crate::language::get_language_tag(path);

            // Accumulate into buffer
            let _ = writeln!(output_buffer, "### {}", path_str);
            let _ = writeln!(output_buffer, "```{}", lang_tag);
            let _ = writeln!(output_buffer, "{}", content);
            let _ = writeln!(output_buffer, "```\n");

            file_count += 1;
        }
    }

    let char_count = output_buffer.chars().count();
    let approx_tokens = char_count as f32 / 3.35;

    // Handle Output Destination
    if let Some(out_path) = options.out {
        if out_path.is_empty() || out_path == "-" {
            print!("{}", output_buffer);
        } else if let Err(e) = fs::write(&out_path, &output_buffer) {
            eprintln!("Error writing to file {}: {}", out_path, e);
        } else {
            eprintln!("Successfully saved to {}", out_path);
        }
    } else {
        // Default to Clipboard
        match arboard::Clipboard::new() {
            Ok(mut clipboard) => {
                if let Err(e) = clipboard.set_text(output_buffer) {
                    eprintln!("Error setting clipboard: {}", e);
                    eprintln!("Fallback: use --out <FILE> to save to a file instead.");
                } else {
                    eprintln!("Successfully copied to clipboard!");
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
            Err(e) => {
                eprintln!("Failed to initialize clipboard: {}", e);
                eprintln!("Fallback: run again with --out <FILE>");
            }
        }
    }

    // Print Warnings for Skipped Files
    if !skipped.is_empty() {
        eprintln!("\nSkipped {} files:", skipped.len());
        for (p, reason) in skipped {
            match reason {
                SkipReason::TooLarge(size) => {
                    eprintln!("  - {} (Too large: {} bytes)", p, size)
                }
                SkipReason::Binary => eprintln!("  - {} (Binary content)", p),
                SkipReason::ReadError(err) => {
                    eprintln!("  - {} (Read error: {})", p, err)
                }
            }
        }
        eprintln!();
    }

    // Print Stats Summary
    eprintln!(
        "{} files yoinked. ~{:.0} tokens ({} chars)",
        file_count, approx_tokens, char_count
    );
}
