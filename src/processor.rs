use crate::cli::YoinkOptions;
use content_inspector::{ContentType, inspect};
use ignore::overrides::{Override, OverrideBuilder};
use ignore::{Match, WalkBuilder};
use std::collections::HashSet;
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

enum SkipReason {
    TooLarge(u64),
    Binary,
    ReadError(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RuleKind {
    Subtree,
    Glob,
    Exact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MatchSpec {
    kind: RuleKind,
    matched_depth: usize,
    anchored: bool,
    literal_prefix_len: usize,
    literal_segment_count: usize,
    leaf_literal_chars: usize,
}

struct CompiledRule {
    raw: String,
    normalized: String,
    anchored: bool,
    dir_only: bool,
    has_glob: bool,
    last_segment_has_glob: bool,
    match_all: bool,
    segments: Vec<String>,
    literal_prefix_len: usize,
    literal_segment_count: usize,
    leaf_literal_chars: usize,
    direct_matcher: Option<Override>,
    subtree_matcher: Option<Override>,
}

fn segment_has_glob(seg: &str) -> bool {
    seg.contains('*') || seg.contains('?') || seg.contains('[')
}

fn build_override(base_path: &Path, pattern: &str) -> Result<Override, ignore::Error> {
    let mut builder = OverrideBuilder::new(base_path);
    builder.add(pattern)?;
    builder.build()
}

fn normalize_raw_pattern(raw: &str, is_exclude: bool) -> (String, bool, bool) {
    let mut s = raw.trim().replace('\\', "/");
    if is_exclude && let Some(stripped) = s.strip_prefix('!') {
        s = stripped.to_string();
    }
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped.to_string();
    }

    let mut dir_only = s.ends_with('/');
    while s.ends_with('/') {
        s.pop();
    }

    if let Some(stripped) = s.strip_suffix("/**") {
        dir_only = true;
        s = stripped.to_string();
        while s.ends_with('/') {
            s.pop();
        }
    }

    let leading_slash = s.starts_with('/');
    while let Some(stripped) = s.strip_prefix('/') {
        s = stripped.to_string();
    }

    (s, leading_slash, dir_only)
}

impl CompiledRule {
    fn compile(base_path: &Path, raw: &str, is_exclude: bool) -> Result<Option<Self>, String> {
        let (normalized, leading_slash, dir_only) = normalize_raw_pattern(raw, is_exclude);

        if normalized.is_empty() || normalized == "**" {
            if raw.trim().is_empty() {
                return Ok(None);
            }
            return Ok(Some(Self {
                raw: raw.to_string(),
                normalized: "**".to_string(),
                anchored: false,
                dir_only: true,
                has_glob: true,
                last_segment_has_glob: true,
                match_all: true,
                segments: Vec::new(),
                literal_prefix_len: 0,
                literal_segment_count: 0,
                leaf_literal_chars: 0,
                direct_matcher: None,
                subtree_matcher: None,
            }));
        }

        let anchored = leading_slash || normalized.contains('/');
        let segments: Vec<String> = normalized
            .split('/')
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let has_glob = segment_has_glob(&normalized);
        let last_segment_has_glob = segments.last().is_some_and(|seg| segment_has_glob(seg));
        let literal_prefix_len = segments
            .iter()
            .take_while(|seg| !segment_has_glob(seg))
            .count();
        let literal_segment_count = segments.iter().filter(|seg| !segment_has_glob(seg)).count();
        let leaf_literal_chars = segments
            .last()
            .map(|seg| {
                seg.chars()
                    .filter(|c| !matches!(c, '*' | '?' | '[' | ']'))
                    .count()
            })
            .unwrap_or(0);

        let mut direct_pat = if anchored {
            format!("/{normalized}")
        } else {
            normalized.clone()
        };
        if dir_only {
            direct_pat.push('/');
        }
        let direct_matcher = build_override(base_path, &direct_pat).map_err(|e| e.to_string())?;

        let subtree_matcher = if dir_only || !last_segment_has_glob {
            let subtree_pat = if anchored {
                format!("/{normalized}/**")
            } else {
                format!("**/{normalized}/**")
            };
            Some(build_override(base_path, &subtree_pat).map_err(|e| e.to_string())?)
        } else {
            None
        };

        Ok(Some(Self {
            raw: raw.to_string(),
            normalized,
            anchored,
            dir_only,
            has_glob,
            last_segment_has_glob,
            match_all: false,
            segments,
            literal_prefix_len,
            literal_segment_count,
            leaf_literal_chars,
            direct_matcher: Some(direct_matcher),
            subtree_matcher,
        }))
    }

    fn conflict_key(&self) -> (&str, bool, bool) {
        (&self.normalized, self.anchored, self.dir_only)
    }

    fn match_entry(&self, base_path: &Path, rel_path: &Path, is_dir: bool) -> Option<MatchSpec> {
        if self.match_all {
            return Some(MatchSpec {
                kind: RuleKind::Subtree,
                matched_depth: 0,
                anchored: false,
                literal_prefix_len: 0,
                literal_segment_count: 0,
                leaf_literal_chars: 0,
            });
        }

        let full_path = base_path.join(rel_path);
        let depth = rel_path.components().count();

        if let Some(ref matcher) = self.direct_matcher
            && matches!(matcher.matched(&full_path, is_dir), Match::Whitelist(_))
        {
            let kind = if is_dir || self.dir_only {
                RuleKind::Subtree
            } else if self.has_glob {
                RuleKind::Glob
            } else {
                RuleKind::Exact
            };
            return Some(MatchSpec {
                kind,
                matched_depth: depth,
                anchored: self.anchored,
                literal_prefix_len: self.literal_prefix_len,
                literal_segment_count: self.literal_segment_count,
                leaf_literal_chars: self.leaf_literal_chars,
            });
        }

        if let Some(ref subtree) = self.subtree_matcher
            && matches!(subtree.matched(&full_path, is_dir), Match::Whitelist(_))
            && let Some(ref direct) = self.direct_matcher
        {
            // Find the deepest ancestor directory matching this rule.
            for ancestor in rel_path.ancestors().skip(1) {
                if ancestor.as_os_str().is_empty() || ancestor == Path::new(".") {
                    continue;
                }
                let anc_full = base_path.join(ancestor);
                if matches!(direct.matched(&anc_full, true), Match::Whitelist(_)) {
                    let anc_depth = ancestor.components().count();
                    return Some(MatchSpec {
                        kind: RuleKind::Subtree,
                        matched_depth: anc_depth,
                        anchored: self.anchored,
                        literal_prefix_len: self.literal_prefix_len,
                        literal_segment_count: self.literal_segment_count,
                        leaf_literal_chars: self.leaf_literal_chars,
                    });
                }
            }
            return Some(MatchSpec {
                kind: RuleKind::Subtree,
                matched_depth: self.literal_prefix_len,
                anchored: self.anchored,
                literal_prefix_len: self.literal_prefix_len,
                literal_segment_count: self.literal_segment_count,
                leaf_literal_chars: self.leaf_literal_chars,
            });
        }

        None
    }

    fn anchored_prefix_matches_dir(&self, dir_segments: &[String]) -> bool {
        if !self.anchored {
            return true;
        }
        for (pat, dir_seg) in self.segments.iter().zip(dir_segments.iter()) {
            if pat == "**" {
                return true;
            }
            if !segment_has_glob(pat) && pat != dir_seg {
                return false;
            }
        }
        // If pattern has fewer segments than the dir, it still covers descendants
        // only when it is a subtree rule (dir_only or non-glob last segment).
        if self.segments.len() < dir_segments.len() {
            return self.dir_only || !self.last_segment_has_glob;
        }
        true
    }
}

/// Returns `Some(true)` if `inc` strictly beats `exc`,
/// `Some(false)` if `exc` strictly beats `inc`,
/// or `None` on an exact specificity tie.
fn compare_include_vs_exclude(inc: MatchSpec, exc: MatchSpec) -> Option<bool> {
    match (inc.kind, exc.kind) {
        (RuleKind::Subtree, RuleKind::Subtree) => {
            let inc_key = (inc.matched_depth, inc.literal_prefix_len, inc.anchored);
            let exc_key = (exc.matched_depth, exc.literal_prefix_len, exc.anchored);
            match inc_key.cmp(&exc_key) {
                std::cmp::Ordering::Greater => Some(true),
                std::cmp::Ordering::Less => Some(false),
                std::cmp::Ordering::Equal => None,
            }
        }
        (RuleKind::Exact, RuleKind::Exact) => {
            let inc_key = (
                inc.matched_depth,
                inc.literal_prefix_len,
                inc.literal_segment_count,
                inc.anchored,
            );
            let exc_key = (
                exc.matched_depth,
                exc.literal_prefix_len,
                exc.literal_segment_count,
                exc.anchored,
            );
            match inc_key.cmp(&exc_key) {
                std::cmp::Ordering::Greater => Some(true),
                std::cmp::Ordering::Less => Some(false),
                std::cmp::Ordering::Equal => None,
            }
        }
        (RuleKind::Glob, RuleKind::Glob) => {
            let inc_key = (
                inc.literal_prefix_len,
                inc.literal_segment_count,
                inc.leaf_literal_chars,
                inc.anchored,
            );
            let exc_key = (
                exc.literal_prefix_len,
                exc.literal_segment_count,
                exc.leaf_literal_chars,
                exc.anchored,
            );
            match inc_key.cmp(&exc_key) {
                std::cmp::Ordering::Greater => Some(true),
                std::cmp::Ordering::Less => Some(false),
                std::cmp::Ordering::Equal => None,
            }
        }
        (RuleKind::Exact, RuleKind::Subtree) => {
            Some(inc.anchored && inc.matched_depth > exc.matched_depth)
        }
        (RuleKind::Exact, RuleKind::Glob) => Some(inc.anchored || !exc.anchored),
        (RuleKind::Subtree, RuleKind::Exact) | (RuleKind::Glob, RuleKind::Exact) => Some(false),
        (RuleKind::Subtree, RuleKind::Glob) => Some(false),
        (RuleKind::Glob, RuleKind::Subtree) => Some(inc.literal_prefix_len > exc.matched_depth),
    }
}

fn best_match<'a>(
    rules: &'a [CompiledRule],
    base_path: &Path,
    rel_path: &Path,
    is_dir: bool,
) -> Option<(&'a CompiledRule, MatchSpec)> {
    let mut best: Option<(&'a CompiledRule, MatchSpec)> = None;
    for rule in rules {
        if let Some(spec) = rule.match_entry(base_path, rel_path, is_dir) {
            let replace = match best {
                None => true,
                Some((_, cur)) => is_more_specific(spec, cur),
            };
            if replace {
                best = Some((rule, spec));
            }
        }
    }
    best
}

fn is_more_specific(a: MatchSpec, b: MatchSpec) -> bool {
    let rank = |k: RuleKind| match k {
        RuleKind::Subtree => 0,
        RuleKind::Glob => 1,
        RuleKind::Exact => 2,
    };
    let a_key = (
        rank(a.kind),
        a.matched_depth,
        a.literal_prefix_len,
        a.literal_segment_count,
        a.leaf_literal_chars,
        a.anchored,
    );
    let b_key = (
        rank(b.kind),
        b.matched_depth,
        b.literal_prefix_len,
        b.literal_segment_count,
        b.leaf_literal_chars,
        b.anchored,
    );
    a_key > b_key
}

struct PathFilter {
    base_path: std::path::PathBuf,
    excludes: Vec<CompiledRule>,
    includes: Vec<CompiledRule>,
    warned_ties: Mutex<HashSet<(String, String)>>,
}

impl PathFilter {
    fn new(base_path: &Path, raw_excludes: &[String], raw_includes: &[String]) -> Self {
        let mut excludes = Vec::new();
        for ex in raw_excludes {
            match CompiledRule::compile(base_path, ex, true) {
                Ok(Some(rule)) => excludes.push(rule),
                Ok(None) => {}
                Err(e) => eprintln!("Warning: Invalid exclude pattern '{}': {}", ex, e),
            }
        }

        let mut includes = Vec::new();
        for inc in raw_includes {
            match CompiledRule::compile(base_path, inc, false) {
                Ok(Some(rule)) => includes.push(rule),
                Ok(None) => {}
                Err(e) => eprintln!("Warning: Invalid include pattern '{}': {}", inc, e),
            }
        }

        let mut warned_ties = HashSet::new();
        for exc in &excludes {
            for inc in &includes {
                if exc.conflict_key() == inc.conflict_key() {
                    let key = (exc.raw.clone(), inc.raw.clone());
                    if warned_ties.insert(key) {
                        eprintln!(
                            "Warning: Conflicting exclude '{}' and include-only '{}' have equal specificity; exclude wins.",
                            exc.raw, inc.raw
                        );
                    }
                }
            }
        }

        Self {
            base_path: base_path.to_path_buf(),
            excludes,
            includes,
            warned_ties: Mutex::new(warned_ties),
        }
    }

    fn record_tie_warning(&self, exc: &str, inc: &str) {
        if let Ok(mut set) = self.warned_ties.lock()
            && set.insert((exc.to_string(), inc.to_string()))
        {
            eprintln!(
                "Warning: Exclude '{}' and include-only '{}' tie in specificity; exclude wins.",
                exc, inc
            );
        }
    }

    fn has_includes(&self) -> bool {
        !self.includes.is_empty()
    }

    fn should_include_file(&self, rel_path: &Path) -> bool {
        let exc = best_match(&self.excludes, &self.base_path, rel_path, false);
        if !self.has_includes() {
            return exc.is_none();
        }

        let Some((inc_rule, inc_spec)) =
            best_match(&self.includes, &self.base_path, rel_path, false)
        else {
            return false;
        };

        let Some((exc_rule, exc_spec)) = exc else {
            return true;
        };

        match compare_include_vs_exclude(inc_spec, exc_spec) {
            Some(inc_wins) => inc_wins,
            None => {
                self.record_tie_warning(&exc_rule.raw, &inc_rule.raw);
                false
            }
        }
    }

    fn should_descend_dir(&self, rel_path: &Path) -> bool {
        let exc = best_match(&self.excludes, &self.base_path, rel_path, true);
        let inc = if self.has_includes() {
            best_match(&self.includes, &self.base_path, rel_path, true)
        } else {
            None
        };

        // Determine whether this directory itself is currently excluded.
        let dir_excluded = match (exc, inc) {
            (None, _) => None,
            (Some((_, exc_spec)), None) => Some(exc_spec),
            (Some((exc_rule, exc_spec)), Some((inc_rule, inc_spec))) => {
                match compare_include_vs_exclude(inc_spec, exc_spec) {
                    Some(true) => None,
                    Some(false) => Some(exc_spec),
                    None => {
                        self.record_tie_warning(&exc_rule.raw, &inc_rule.raw);
                        Some(exc_spec)
                    }
                }
            }
        };

        if !self.has_includes() {
            return dir_excluded.is_none();
        }

        let dir_segments: Vec<String> = rel_path
            .components()
            .filter_map(|c| {
                let s = c.as_os_str().to_string_lossy();
                if s == "." || s.is_empty() {
                    None
                } else {
                    Some(s.into_owned())
                }
            })
            .collect();

        if let Some(exc_spec) = dir_excluded {
            // Only descend into an excluded directory if an anchored include rule
            // matches this directory's prefix and is strictly more specific.
            return self.includes.iter().any(|inc_rule| {
                if !inc_rule.anchored || !inc_rule.anchored_prefix_matches_dir(&dir_segments) {
                    return false;
                }
                if inc_rule.last_segment_has_glob {
                    inc_rule.literal_prefix_len > exc_spec.matched_depth
                } else {
                    inc_rule.segments.len() > exc_spec.matched_depth
                }
            });
        }

        // Not excluded: descend if any include rule could match this dir or a descendant.
        self.includes.iter().any(|inc_rule| {
            if inc_rule.match_all || !inc_rule.anchored {
                return true;
            }
            inc_rule.anchored_prefix_matches_dir(&dir_segments)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HiddenMatch {
    None,
    UnhideOnly,
    ForceInclude,
}

struct HiddenRule {
    normalized: String,
    dir_only: bool,
    is_glob: bool,
    is_root_file: bool,
    literal_prefix: String,
    matcher: Option<Override>,
}

struct HiddenFilter {
    base_path: std::path::PathBuf,
    rules: Vec<HiddenRule>,
}

impl HiddenFilter {
    fn new(base_path: &Path, raw_patterns: &[String]) -> Self {
        let mut rules = Vec::new();
        for raw in raw_patterns {
            let (normalized, _, dir_only) = normalize_raw_pattern(raw, false);
            if normalized.is_empty() {
                continue;
            }
            let is_glob = normalized.contains('*');
            let is_root_file = !is_glob && !dir_only && base_path.join(&normalized).is_file();

            let literal_prefix = if is_glob {
                normalized
                    .split('/')
                    .take_while(|seg| !segment_has_glob(seg))
                    .collect::<Vec<_>>()
                    .join("/")
            } else {
                normalized.clone()
            };

            let matcher = if is_glob {
                let pat = if normalized.contains('/') {
                    format!("/{normalized}")
                } else {
                    normalized.clone()
                };
                match build_override(base_path, &pat) {
                    Ok(m) => Some(m),
                    Err(e) => {
                        eprintln!("Warning: Invalid include-hidden pattern '{}': {}", raw, e);
                        continue;
                    }
                }
            } else {
                None
            };

            rules.push(HiddenRule {
                normalized,
                dir_only,
                is_glob,
                is_root_file,
                literal_prefix,
                matcher,
            });
        }
        Self {
            base_path: base_path.to_path_buf(),
            rules,
        }
    }

    fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    fn classify(&self, rel_path: &Path, rel_str: &str, is_dir: bool) -> HiddenMatch {
        let mut result = HiddenMatch::None;
        let full_path = self.base_path.join(rel_path);

        for rule in &self.rules {
            if rule.is_glob {
                if let Some(ref m) = rule.matcher
                    && matches!(m.matched(&full_path, is_dir), Match::Whitelist(_))
                {
                    return HiddenMatch::ForceInclude;
                }
                if is_dir && self.rule_could_match_inside_dir(rule, rel_str) {
                    result = HiddenMatch::UnhideOnly;
                }
            } else if rel_str == rule.normalized {
                if rule.is_root_file || (!rule.dir_only && !is_dir) {
                    return HiddenMatch::ForceInclude;
                }
                result = HiddenMatch::UnhideOnly;
            } else if rel_str.starts_with(&format!("{}/", rule.normalized))
                || rule.normalized.starts_with(&format!("{}/", rel_str))
            {
                result = HiddenMatch::UnhideOnly;
            }
        }
        result
    }

    fn rule_could_match_inside_dir(&self, rule: &HiddenRule, rel_str: &str) -> bool {
        if rule.literal_prefix.is_empty() {
            return true;
        }
        rel_str == rule.literal_prefix
            || rel_str.starts_with(&format!("{}/", rule.literal_prefix))
            || rule.literal_prefix.starts_with(&format!("{}/", rel_str))
    }

    fn could_force_include_descendant(&self, rel_str: &str) -> bool {
        self.rules.iter().any(|rule| {
            if rule.is_glob {
                self.rule_could_match_inside_dir(rule, rel_str)
            } else if rule.is_root_file || !rule.dir_only {
                rule.normalized.starts_with(&format!("{}/", rel_str))
            } else {
                false
            }
        })
    }
}

pub fn process_codebase(options: YoinkOptions) {
    let base_path = Path::new(&options.path);
    let mut builder = WalkBuilder::new(base_path);

    builder.max_depth(options.depth);

    let hidden_filter = HiddenFilter::new(base_path, &options.include_hidden);
    builder.hidden(hidden_filter.is_empty());

    let path_filter = PathFilter::new(base_path, &options.exclude, &options.include_only);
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
        }

        let is_dir = entry.file_type().is_some_and(|ft| ft.is_dir());
        let is_hidden = rel_path.components().any(|comp| {
            let name = comp.as_os_str().to_string_lossy();
            name.starts_with('.') && name != "." && name != ".."
        });

        let hidden_match = if !hidden_filter.is_empty() {
            hidden_filter.classify(rel_path, rel_str, is_dir)
        } else {
            HiddenMatch::None
        };

        if is_hidden && hidden_match == HiddenMatch::None {
            return false;
        }

        // Individual files and `*` globs in include_hidden force-override exclude.
        if hidden_match == HiddenMatch::ForceInclude {
            return true;
        }

        if is_dir {
            if hidden_filter.could_force_include_descendant(rel_str) {
                return true;
            }
            path_filter.should_descend_dir(rel_path)
        } else {
            path_filter.should_include_file(rel_path)
        }
    });

    let mut output_buffer = String::new();
    let mut file_count = 0;
    let mut skipped: Vec<(String, SkipReason)> = Vec::new();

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
            let content = crate::stripper::clean_content(&content, path, options.strip_comments);
            let lang_tag = crate::language::get_language_tag(path);

            let _ = writeln!(output_buffer, "### {}", path_str);
            let _ = writeln!(output_buffer, "```{}", lang_tag);
            let _ = writeln!(output_buffer, "{}", content);
            let _ = writeln!(output_buffer, "```\n");

            file_count += 1;
        }
    }

    let char_count = output_buffer.chars().count();
    let approx_tokens = char_count as f32 / 3.35;

    if let Some(out_path) = options.out {
        if out_path.is_empty() || out_path == "-" {
            print!("{}", output_buffer);
        } else if let Err(e) = fs::write(&out_path, &output_buffer) {
            eprintln!("Error writing to file {}: {}", out_path, e);
        } else {
            eprintln!("Successfully saved to {}", out_path);
        }
    } else {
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

    eprintln!(
        "{} files yoinked. ~{:.0} tokens ({} chars)",
        file_count, approx_tokens, char_count
    );
}
