use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CkError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Regex error: {0}")]
    Regex(#[from] regex::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Search error: {0}")]
    Search(String),

    #[error("Span validation error: {0}")]
    SpanValidation(String),

    #[error("Other error: {0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, CkError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Haskell,
    Go,
    Java,
    C,
    Cpp,
    CSharp,
    Ruby,
    Php,
    Swift,
    Kotlin,
    Zig,
    Dart,
    Elixir,
    Markdown,
}

impl Language {
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_lowercase().as_str() {
            "rs" => Some(Language::Rust),
            "py" => Some(Language::Python),
            "js" => Some(Language::JavaScript),
            "ts" | "tsx" => Some(Language::TypeScript),
            "hs" | "lhs" => Some(Language::Haskell),
            "go" => Some(Language::Go),
            "java" => Some(Language::Java),
            "c" => Some(Language::C),
            "cpp" | "cc" | "cxx" | "c++" => Some(Language::Cpp),
            "h" | "hpp" => Some(Language::Cpp),
            "cs" => Some(Language::CSharp),
            "rb" => Some(Language::Ruby),
            "php" => Some(Language::Php),
            "swift" => Some(Language::Swift),
            "kt" | "kts" => Some(Language::Kotlin),
            "zig" => Some(Language::Zig),
            "dart" => Some(Language::Dart),
            "ex" | "exs" => Some(Language::Elixir),
            "md" | "markdown" | "mdx" => Some(Language::Markdown),
            _ => None,
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        path.extension()
            .and_then(|ext| ext.to_str())
            .and_then(Self::from_extension)
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Language::Rust => "rust",
            Language::Python => "python",
            Language::JavaScript => "javascript",
            Language::TypeScript => "typescript",
            Language::Haskell => "haskell",
            Language::Go => "go",
            Language::Java => "java",
            Language::C => "c",
            Language::Cpp => "cpp",
            Language::CSharp => "csharp",
            Language::Ruby => "ruby",
            Language::Php => "php",
            Language::Swift => "swift",
            Language::Kotlin => "kotlin",
            Language::Zig => "zig",
            Language::Dart => "dart",
            Language::Elixir => "elixir",
            Language::Markdown => "markdown",
        };
        write!(f, "{name}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub byte_start: usize,
    pub byte_end: usize,
    pub line_start: usize,
    pub line_end: usize,
}

impl Span {
    pub fn new(
        byte_start: usize,
        byte_end: usize,
        line_start: usize,
        line_end: usize,
    ) -> Result<Self> {
        let span = Self {
            byte_start,
            byte_end,
            line_start,
            line_end,
        };
        span.validate()?;
        Ok(span)
    }

    pub fn new_unchecked(
        byte_start: usize,
        byte_end: usize,
        line_start: usize,
        line_end: usize,
    ) -> Self {
        Self {
            byte_start,
            byte_end,
            line_start,
            line_end,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.line_start == 0 {
            return Err(CkError::SpanValidation(
                "Line start cannot be zero (lines are 1-indexed)".to_string(),
            ));
        }

        if self.line_end == 0 {
            return Err(CkError::SpanValidation(
                "Line end cannot be zero (lines are 1-indexed)".to_string(),
            ));
        }

        if self.byte_start > self.byte_end {
            return Err(CkError::SpanValidation(format!(
                "Invalid byte range: start ({}) > end ({})",
                self.byte_start, self.byte_end
            )));
        }

        if self.line_start > self.line_end {
            return Err(CkError::SpanValidation(format!(
                "Invalid line range: start ({}) > end ({})",
                self.line_start, self.line_end
            )));
        }

        Ok(())
    }

    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    pub fn byte_len(&self) -> usize {
        self.byte_end.saturating_sub(self.byte_start)
    }

    pub fn line_count(&self) -> usize {
        self.line_end.saturating_sub(self.line_start) + 1
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub file: PathBuf,
    pub span: Span,
    pub score: f32,
    pub preview: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<Language>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchSignals {
    pub lex_rank: Option<usize>,
    pub vec_rank: Option<usize>,
    pub rrf_score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonSearchResult {
    pub file: String,
    pub span: Span,
    pub lang: Option<Language>,
    pub symbol: Option<String>,
    pub score: f32,
    pub signals: SearchSignals,
    pub preview: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonlSearchResult {
    pub path: String,
    pub span: Span,
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f32>,
}

impl JsonlSearchResult {
    pub fn from_search_result(result: &SearchResult, include_snippet: bool) -> Self {
        Self {
            path: result.file.to_string_lossy().to_string(),
            span: result.span.clone(),
            language: result.lang.as_ref().map(std::string::ToString::to_string),
            snippet: if include_snippet {
                Some(result.preview.clone())
            } else {
                None
            },
            score: if result.score >= 0.0 {
                Some(result.score)
            } else {
                None
            },
        }
    }
}

fn format_skip_warning(
    skipped_matches: usize,
    skipped_matching_files: usize,
    probe_truncated: bool,
    singular_noun: &str,
    plural_noun: &str,
    truncated_noun: &str,
    flag: &str,
) -> Option<String> {
    if skipped_matches > 0 {
        let prefix = if probe_truncated { "at least " } else { "" };
        let match_word = if skipped_matches == 1 {
            "match"
        } else {
            "matches"
        };
        let file_word = if skipped_matching_files == 1 {
            singular_noun
        } else {
            plural_noun
        };
        Some(format!(
            "Warning: {prefix}{skipped_matches} {match_word} in {skipped_matching_files} {file_word} skipped (use {flag} to include)"
        ))
    } else if probe_truncated {
        Some(format!(
            "Warning: {truncated_noun} skipped (use {flag} to include)"
        ))
    } else {
        None
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HiddenSkipSummary {
    pub skipped_matching_files: usize,
    pub skipped_matches: usize,
    pub probe_truncated: bool,
}

impl HiddenSkipSummary {
    pub fn should_warn(&self) -> bool {
        self.skipped_matches > 0 || self.probe_truncated
    }

    pub fn warning_message(&self) -> Option<String> {
        format_skip_warning(
            self.skipped_matches,
            self.skipped_matching_files,
            self.probe_truncated,
            "hidden file",
            "hidden files",
            "hidden files/directories",
            "--hidden",
        )
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DefaultExcludeSkipSummary {
    pub skipped_matching_files: usize,
    pub skipped_matches: usize,
    pub probe_truncated: bool,
}

impl DefaultExcludeSkipSummary {
    pub fn should_warn(&self) -> bool {
        self.skipped_matches > 0 || self.probe_truncated
    }

    pub fn warning_message(&self) -> Option<String> {
        format_skip_warning(
            self.skipped_matches,
            self.skipped_matching_files,
            self.probe_truncated,
            "default-excluded file",
            "default-excluded files",
            "default-excluded files/directories",
            "--no-default-excludes",
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct SearchOutcome {
    pub results: Vec<SearchResult>,
    pub hidden_skipped: HiddenSkipSummary,
    pub default_excludes_skipped: DefaultExcludeSkipSummary,
}

#[derive(Debug, Clone)]
pub struct IncludePattern {
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
pub struct FileCollectionOptions {
    pub respect_gitignore: bool,
    pub use_ckignore: bool,
    pub exclude_patterns: Vec<String>,
    pub use_default_excludes: bool,
    pub show_hidden: bool,
}

impl Default for FileCollectionOptions {
    fn default() -> Self {
        Self {
            respect_gitignore: true,
            use_ckignore: true,
            exclude_patterns: Vec::new(),
            use_default_excludes: false,
            show_hidden: false,
        }
    }
}

impl From<&SearchOptions> for FileCollectionOptions {
    fn from(opts: &SearchOptions) -> Self {
        Self {
            respect_gitignore: opts.respect_gitignore,
            use_ckignore: opts.use_ckignore,
            exclude_patterns: opts.exclude_patterns.clone(),
            use_default_excludes: opts.use_default_excludes,
            show_hidden: opts.hidden,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SearchOptions {
    pub query: String,
    pub path: PathBuf,
    pub top_k: Option<usize>,
    pub case_insensitive: bool,
    pub whole_word: bool,
    pub fixed_string: bool,
    pub line_numbers: bool,
    pub context_lines: usize,
    pub before_context_lines: usize,
    pub after_context_lines: usize,
    pub recursive: bool,
    pub json_output: bool,
    pub jsonl_output: bool,
    pub no_snippet: bool,
    pub show_filenames: bool,
    pub files_with_matches: bool,
    pub files_without_matches: bool,
    pub exclude_patterns: Vec<String>,
    pub include_patterns: Vec<IncludePattern>,
    pub respect_gitignore: bool,
    pub use_ckignore: bool,
    pub use_default_excludes: bool,
    pub hidden: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            query: String::new(),
            path: PathBuf::from("."),
            top_k: None,
            case_insensitive: false,
            whole_word: false,
            fixed_string: false,
            line_numbers: false,
            context_lines: 0,
            before_context_lines: 0,
            after_context_lines: 0,
            recursive: true,
            json_output: false,
            jsonl_output: false,
            no_snippet: false,
            show_filenames: false,
            files_with_matches: false,
            files_without_matches: false,
            exclude_patterns: Vec::new(),
            include_patterns: Vec::new(),
            respect_gitignore: true,
            use_ckignore: true,
            use_default_excludes: true,
            hidden: false,
        }
    }
}

pub fn get_default_exclude_patterns() -> Vec<String> {
    vec![
        // VCS metadata
        ".git".to_string(),
        ".svn".to_string(),
        ".hg".to_string(),
        // Vendored and snapshot directories often committed to git
        "vendor".to_string(),
        "third_party".to_string(),
        "snapshots".to_string(),
        "__snapshots__".to_string(),
        // Lockfiles
        "*.lock".to_string(),
        "package-lock.json".to_string(),
        "pnpm-lock.yaml".to_string(),
        "bun.lockb".to_string(),
        "go.sum".to_string(),
        // Structured data, dumps, and test snapshots
        "*.json".to_string(),
        "*.jsonl".to_string(),
        "*.ndjson".to_string(),
        "*.csv".to_string(),
        "*.tsv".to_string(),
        "*.xml".to_string(),
        "*.sql".to_string(),
        "*.snap".to_string(),
        "*.har".to_string(),
        // Minified, bundled, sourcemap, and generated code
        "*.min.js".to_string(),
        "*.min.css".to_string(),
        "*.bundle.js".to_string(),
        "*.chunk.js".to_string(),
        "*.map".to_string(),
        "*.pb.go".to_string(),
        "*_pb2.py".to_string(),
        "*.generated.*".to_string(),
        "*.g.dart".to_string(),
        // Non-code assets and fonts
        "*.svg".to_string(),
        "*.woff".to_string(),
        "*.woff2".to_string(),
        "*.ttf".to_string(),
        "*.eot".to_string(),
        "*.otf".to_string(),
        "*.pdf".to_string(),
        "*.wasm".to_string(),
    ]
}

pub fn get_gitignore_fallback_patterns() -> Vec<String> {
    vec![
        "target".to_string(),
        "build".to_string(),
        "dist".to_string(),
        "out".to_string(),
        "node_modules".to_string(),
        ".gradle".to_string(),
        ".mvn".to_string(),
        "bin".to_string(),
        "obj".to_string(),
        "venv".to_string(),
        ".venv".to_string(),
        "env".to_string(),
        ".env".to_string(),
        "__pycache__".to_string(),
        ".pytest_cache".to_string(),
        ".mypy_cache".to_string(),
        ".ruff_cache".to_string(),
        ".tox".to_string(),
        ".next".to_string(),
        ".nuxt".to_string(),
        ".svelte-kit".to_string(),
        ".turbo".to_string(),
        ".parcel-cache".to_string(),
        ".cache".to_string(),
        "coverage".to_string(),
        ".nyc_output".to_string(),
        "htmlcov".to_string(),
        "Pods".to_string(),
        ".terraform".to_string(),
        ".direnv".to_string(),
        ".vscode".to_string(),
        ".idea".to_string(),
        ".eclipse".to_string(),
        "tmp".to_string(),
        "temp".to_string(),
        ".tmp".to_string(),
        "*.log".to_string(),
        "*.pyc".to_string(),
        "*.o".to_string(),
        "*.so".to_string(),
        "*.dylib".to_string(),
        "*.exe".to_string(),
    ]
}

pub fn has_gitignore(path: &Path) -> bool {
    let start_dir = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };

    let resolved = start_dir.canonicalize().unwrap_or_else(|_| {
        std::env::current_dir()
            .map(|cwd| cwd.join(start_dir))
            .unwrap_or_else(|_| start_dir.to_path_buf())
    });

    if resolved.join(".gitignore").is_file() {
        return true;
    }

    let git_root = resolved.ancestors().find(|dir| dir.join(".git").exists());

    if let Some(root) = git_root {
        for dir in resolved.ancestors() {
            if dir.join(".gitignore").is_file() {
                return true;
            }
            if dir == root {
                break;
            }
        }
    }

    false
}

pub fn get_default_ckignore_content() -> &'static str {
    r"# .ckignore - Default patterns for ck regex search
# Syntax: same as .gitignore (glob patterns, ! for negation)

# Images
*.png
*.jpg
*.jpeg
*.gif
*.bmp
*.svg
*.ico
*.webp
*.tiff

# Video
*.mp4
*.avi
*.mov
*.mkv
*.wmv
*.flv
*.webm

# Audio
*.mp3
*.wav
*.flac
*.aac
*.ogg
*.m4a

# Binary/Compiled
*.exe
*.dll
*.so
*.dylib
*.a
*.lib
*.obj
*.o

# Archives
*.zip
*.tar
*.tar.gz
*.tgz
*.rar
*.7z
*.bz2
*.gz

# Data files
*.db
*.sqlite
*.sqlite3
*.parquet
*.arrow
"
}

pub fn build_exclude_patterns(additional_excludes: &[String], use_defaults: bool) -> Vec<String> {
    let mut patterns = Vec::new();
    patterns.extend(additional_excludes.iter().cloned());
    if use_defaults {
        patterns.extend(get_default_exclude_patterns());
    }
    patterns
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_span_validation() {
        let span = Span::new(0, 10, 1, 2).unwrap();
        assert_eq!(span.byte_start, 0);
        assert_eq!(span.byte_end, 10);
        assert_eq!(span.line_start, 1);
        assert_eq!(span.line_end, 2);
        assert!(span.is_valid());

        // Zero line numbers
        assert!(Span::new(0, 10, 0, 1).is_err());
        assert!(Span::new(0, 10, 1, 0).is_err());

        // Inverted byte range
        assert!(Span::new(10, 5, 1, 1).is_err());

        // Inverted line range
        assert!(Span::new(0, 10, 2, 1).is_err());
    }

    #[test]
    fn test_language_detection() {
        assert_eq!(Language::from_extension("rs"), Some(Language::Rust));
        assert_eq!(Language::from_extension("py"), Some(Language::Python));
        assert_eq!(Language::from_extension("js"), Some(Language::JavaScript));
        assert_eq!(Language::from_extension("unknown"), None);
    }

    #[test]
    fn test_exclude_patterns() {
        let excludes = vec!["custom_dir".to_string()];
        let combined = build_exclude_patterns(&excludes, true);
        assert!(combined.contains(&"custom_dir".to_string()));
        assert!(combined.contains(&".git".to_string()));
        assert!(combined.contains(&"*.json".to_string()));
        assert!(combined.contains(&"*.lock".to_string()));
        assert!(!combined.contains(&"node_modules".to_string()));

        let fallback = get_gitignore_fallback_patterns();
        assert!(fallback.contains(&"node_modules".to_string()));
        assert!(fallback.contains(&"target".to_string()));
        assert!(fallback.contains(&"*.log".to_string()));

        let without_defaults = build_exclude_patterns(&excludes, false);
        assert_eq!(without_defaults, vec!["custom_dir".to_string()]);
    }

    #[test]
    fn test_hidden_skip_warning_message() {
        let none = HiddenSkipSummary::default();
        assert!(!none.should_warn());
        assert_eq!(none.warning_message(), None);

        let single = HiddenSkipSummary {
            skipped_matching_files: 1,
            skipped_matches: 1,
            probe_truncated: false,
        };
        assert!(single.should_warn());
        assert_eq!(
            single.warning_message().as_deref(),
            Some("Warning: 1 match in 1 hidden file skipped (use --hidden to include)")
        );

        let plural = HiddenSkipSummary {
            skipped_matching_files: 2,
            skipped_matches: 5,
            probe_truncated: false,
        };
        assert_eq!(
            plural.warning_message().as_deref(),
            Some("Warning: 5 matches in 2 hidden files skipped (use --hidden to include)")
        );

        let truncated_with_matches = HiddenSkipSummary {
            skipped_matching_files: 1,
            skipped_matches: 3,
            probe_truncated: true,
        };
        assert_eq!(
            truncated_with_matches.warning_message().as_deref(),
            Some("Warning: at least 3 matches in 1 hidden file skipped (use --hidden to include)")
        );

        let truncated_only = HiddenSkipSummary {
            skipped_matching_files: 0,
            skipped_matches: 0,
            probe_truncated: true,
        };
        assert_eq!(
            truncated_only.warning_message().as_deref(),
            Some("Warning: hidden files/directories skipped (use --hidden to include)")
        );
    }

    #[test]
    fn test_default_exclude_skip_warning_message() {
        let none = DefaultExcludeSkipSummary::default();
        assert!(!none.should_warn());
        assert_eq!(none.warning_message(), None);

        let single = DefaultExcludeSkipSummary {
            skipped_matching_files: 1,
            skipped_matches: 1,
            probe_truncated: false,
        };
        assert!(single.should_warn());
        assert_eq!(
            single.warning_message().as_deref(),
            Some(
                "Warning: 1 match in 1 default-excluded file skipped (use --no-default-excludes to include)"
            )
        );

        let plural = DefaultExcludeSkipSummary {
            skipped_matching_files: 2,
            skipped_matches: 5,
            probe_truncated: false,
        };
        assert_eq!(
            plural.warning_message().as_deref(),
            Some(
                "Warning: 5 matches in 2 default-excluded files skipped (use --no-default-excludes to include)"
            )
        );

        let truncated_with_matches = DefaultExcludeSkipSummary {
            skipped_matching_files: 1,
            skipped_matches: 3,
            probe_truncated: true,
        };
        assert_eq!(
            truncated_with_matches.warning_message().as_deref(),
            Some(
                "Warning: at least 3 matches in 1 default-excluded file skipped (use --no-default-excludes to include)"
            )
        );

        let truncated_only = DefaultExcludeSkipSummary {
            skipped_matching_files: 0,
            skipped_matches: 0,
            probe_truncated: true,
        };
        assert_eq!(
            truncated_only.warning_message().as_deref(),
            Some(
                "Warning: default-excluded files/directories skipped (use --no-default-excludes to include)"
            )
        );
    }
}
