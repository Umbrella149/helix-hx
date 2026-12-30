use std::borrow::Cow;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAJOR: &str = env!("CARGO_PKG_VERSION_MAJOR");
const MINOR: &str = env!("CARGO_PKG_VERSION_MINOR");
const PATCH: &str = env!("CARGO_PKG_VERSION_PATCH");

/// Selected Tree-sitter grammars to compile and statically link into the binary.
/// Tuple: (grammar_id, subpath_inside_source_dir)
const EMBEDDED_GRAMMARS: &[(&str, &str)] = &[
    ("bash", "src"),
    ("c", "src"),
    ("cmake", "src"),
    ("comment", "src"),
    ("cpp", "src"),
    ("css", "src"),
    ("diff", "src"),
    ("dockerfile", "src"),
    ("git-rebase", "src"),
    ("gitcommit", "src"),
    ("go", "src"),
    ("html", "src"),
    ("javascript", "src"),
    ("jsdoc", "src"),
    ("json", "src"),
    ("lua", "src"),
    ("make", "src"),
    ("markdown", "tree-sitter-markdown/src"),
    ("markdown_inline", "tree-sitter-markdown-inline/src"),
    ("nix", "src"),
    ("proto", "src"),
    ("python", "src"),
    ("regex", "src"),
    ("rust", "src"),
    ("sql", "src"),
    ("svelte", "crates/tree-sitter-svelte/src"),
    ("toml", "src"),
    ("tsx", "tsx/src"),
    ("typescript", "typescript/src"),
    ("vue", "src"),
    ("yaml", "src"),
    ("zig", "src"),
];

/// Query directories to embed into the binary (including inherited query directories).
const EMBEDDED_QUERY_DIRS: &[&str] = &[
    "_javascript",
    "_jsx",
    "_typescript",
    "bash",
    "c",
    "cmake",
    "comment",
    "cpp",
    "cross-config",
    "css",
    "diff",
    "docker-compose",
    "dockerfile",
    "ecma",
    "env",
    "git-cliff-config",
    "git-commit",
    "git-notes",
    "git-rebase",
    "github-action",
    "gitlab-ci",
    "go",
    "html",
    "javascript",
    "jjconfig",
    "jsdoc",
    "json",
    "json-ld",
    "jsonc",
    "jsx",
    "lua",
    "make",
    "markdown",
    "markdown-rustdoc",
    "markdown.inline",
    "miseconfig",
    "nestedtext",
    "nix",
    "pkgbuild",
    "protobuf",
    "python",
    "quarto",
    "regex",
    "rmarkdown",
    "rust",
    "rust-format-args-macro",
    "sage",
    "sql",
    "starlark",
    "svelte",
    "tilt",
    "toml",
    "tsx",
    "typescript",
    "vue",
    "webc",
    "woodpecker-ci",
    "yaml",
    "zig",
];

fn main() {
    let git_hash = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|x| String::from_utf8(x.stdout).ok())
        .or_else(|| option_env!("HELIX_NIX_BUILD_REV").map(|s| s.to_string()));

    let minor = if MINOR.len() == 1 {
        // Print single-digit months in '0M' format
        format!("0{MINOR}")
    } else {
        MINOR.to_string()
    };
    let calver = if PATCH == "0" {
        format!("{MAJOR}.{minor}")
    } else {
        format!("{MAJOR}.{minor}.{PATCH}")
    };
    let version: Cow<_> = match &git_hash {
        Some(git_hash) => format!("{} ({})", calver, &git_hash[..8]).into(),
        None => calver.into(),
    };

    println!(
        "cargo:rustc-env=BUILD_TARGET={}",
        std::env::var("TARGET").unwrap()
    );

    println!("cargo:rustc-env=VERSION_AND_GIT_HASH={}", version);

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace_root = manifest_dir.parent().unwrap().to_path_buf();
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    println!("cargo:rerun-if-changed=build.rs");
    println!(
        "cargo:rerun-if-changed={}",
        workspace_root.join("languages.toml").display()
    );

    build_embedded_grammars(&workspace_root, &out_dir);
    generate_embedded_queries(&workspace_root, &out_dir);

    if git_hash.is_none() {
        return;
    }

    let Some(git_dir): Option<String> = Command::new("git")
        .args(["rev-parse", "--git-dir"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|x| String::from_utf8(x.stdout).ok())
        .map(|x| x.trim().to_string())
    else {
        return;
    };
    let head = Path::new(&git_dir).join("HEAD");
    if head.exists() {
        println!("cargo:rerun-if-changed={}", head.display());
    }
    let Some(head_ref): Option<String> = Command::new("git")
        .args(["symbolic-ref", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|x| String::from_utf8(x.stdout).ok())
        .map(|x| x.trim().to_string())
    else {
        return;
    };
    let head_ref = Path::new(&git_dir).join(head_ref);
    if head_ref.exists() {
        println!("cargo:rerun-if-changed={}", head_ref.display());
    }
}

fn build_embedded_grammars(workspace_root: &Path, out_dir: &Path) {
    let sources_root = workspace_root.join("runtime/grammars/sources");
    let obj_dir = out_dir.join("embedded_grammars");
    fs::create_dir_all(&obj_dir).expect("Failed to create embedded_grammars dir");

    let mut available: Vec<(&str, PathBuf)> = Vec::new();
    for &(name, subpath) in EMBEDDED_GRAMMARS {
        let src_dir = sources_root.join(name).join(subpath);
        if src_dir.join("parser.c").exists() {
            available.push((name, src_dir));
        }
    }

    let mut has_cpp = false;
    let mut final_objects: Vec<PathBuf> = Vec::new();

    if !available.is_empty() {
        let results: Vec<(String, PathBuf, bool)> = std::thread::scope(|s| {
            let mut handles = Vec::new();
            for (name, src_dir) in &available {
                let obj_dir = obj_dir.clone();
                let name = *name;
                let src_dir = src_dir.clone();
                handles.push(s.spawn(move || compile_single_grammar(name, &src_dir, &obj_dir)));
            }
            handles
                .into_iter()
                .map(|h| h.join().expect("Grammar compilation thread panicked"))
                .collect()
        });

        for (_name, obj_path, used_cpp) in results {
            if used_cpp {
                has_cpp = true;
            }
            final_objects.push(obj_path);
        }

        let archive_path = out_dir.join("libembedded_grammars.a");
        if archive_path.exists() {
            let _ = fs::remove_file(&archive_path);
        }
        let mut ar_cmd = Command::new("ar");
        ar_cmd.arg("rcs").arg(&archive_path);
        for obj in &final_objects {
            ar_cmd.arg(obj);
        }
        let status = ar_cmd.status().expect("Failed to execute ar");
        assert!(status.success(), "ar failed to create libembedded_grammars.a");

        println!("cargo:rustc-link-search=native={}", out_dir.display());
        println!("cargo:rustc-link-lib=static=embedded_grammars");
        if has_cpp {
            println!("cargo:rustc-link-lib=stdc++");
        }
    }

    // Generate Rust binding file
    let rs_path = out_dir.join("embedded_grammars.rs");
    let mut f = fs::File::create(&rs_path).expect("Failed to create embedded_grammars.rs");
    writeln!(f, "extern \"C\" {{").unwrap();
    for (name, _) in &available {
        let sym = format!("tree_sitter_{}", name.replace('-', "_"));
        writeln!(f, "    fn {sym}() -> *const std::ffi::c_void;").unwrap();
    }
    writeln!(f, "}}").unwrap();
    writeln!(
        f,
        "pub fn get_embedded_grammar_fn(name: &str) -> Option<unsafe extern \"C\" fn() -> *const std::ffi::c_void> {{"
    )
    .unwrap();
    writeln!(f, "    match name {{").unwrap();
    for (name, _) in &available {
        let sym = format!("tree_sitter_{}", name.replace('-', "_"));
        writeln!(f, "        \"{name}\" => Some({sym}),").unwrap();
    }
    writeln!(f, "        _ => None,").unwrap();
    writeln!(f, "    }}").unwrap();
    writeln!(f, "}}").unwrap();
}

fn compile_single_grammar(name: &str, src_dir: &Path, obj_dir: &Path) -> (String, PathBuf, bool) {
    let sym = format!("tree_sitter_{}", name.replace('-', "_"));
    let final_obj = obj_dir.join(format!("{name}.o"));
    let scanner_cc = src_dir.join("scanner.cc");
    let scanner_c = src_dir.join("scanner.c");
    let used_cpp = scanner_cc.exists();

    if final_obj.exists() {
        return (name.to_string(), final_obj, used_cpp);
    }

    let parser_obj = obj_dir.join(format!("{name}_parser.o"));
    let parser_c = src_dir.join("parser.c");

    let status = Command::new("cc")
        .args(["-O3", "-fPIC", "-std=c11", "-w", "-I"])
        .arg(src_dir)
        .arg("-c")
        .arg(&parser_c)
        .arg("-o")
        .arg(&parser_obj)
        .status()
        .expect("Failed to run cc for parser.c");
    assert!(status.success(), "Failed to compile parser.c for {name}");

    let mut objs_to_merge = vec![parser_obj];

    if scanner_c.exists() {
        let scanner_obj = obj_dir.join(format!("{name}_scanner.o"));
        let status = Command::new("cc")
            .args(["-O3", "-fPIC", "-std=c11", "-w", "-I"])
            .arg(src_dir)
            .arg("-c")
            .arg(&scanner_c)
            .arg("-o")
            .arg(&scanner_obj)
            .status()
            .expect("Failed to run cc for scanner.c");
        assert!(status.success(), "Failed to compile scanner.c for {name}");
        objs_to_merge.push(scanner_obj);
    } else if used_cpp {
        let scanner_obj = obj_dir.join(format!("{name}_scanner.o"));
        let status = Command::new("c++")
            .args(["-O3", "-fPIC", "-std=c++14", "-fno-exceptions", "-w", "-I"])
            .arg(src_dir)
            .arg("-c")
            .arg(&scanner_cc)
            .arg("-o")
            .arg(&scanner_obj)
            .status()
            .expect("Failed to run c++ for scanner.cc");
        assert!(status.success(), "Failed to compile scanner.cc for {name}");
        objs_to_merge.push(scanner_obj);
    }

    let combined_obj = obj_dir.join(format!("{name}_combined.o"));
    let mut ld_cmd = Command::new("ld");
    ld_cmd.arg("-r").arg("-o").arg(&combined_obj);
    for o in &objs_to_merge {
        ld_cmd.arg(o);
    }
    let status = ld_cmd.status().expect("Failed to run ld -r");
    assert!(status.success(), "ld -r failed for {name}");

    // Keep only the entry symbol `tree_sitter_<sym>` global to prevent any C symbol collisions
    let status = Command::new("objcopy")
        .arg(format!("--keep-global-symbol={sym}"))
        .arg(&combined_obj)
        .arg(&final_obj)
        .status()
        .expect("Failed to run objcopy");
    assert!(status.success(), "objcopy failed for {name}");

    let _ = fs::remove_file(&combined_obj);
    for o in objs_to_merge {
        let _ = fs::remove_file(o);
    }

    (name.to_string(), final_obj, used_cpp)
}

fn generate_embedded_queries(workspace_root: &Path, out_dir: &Path) {
    let queries_root = workspace_root.join("runtime/queries");
    let rs_path = out_dir.join("embedded_queries.rs");
    let mut f = fs::File::create(&rs_path).expect("Failed to create embedded_queries.rs");

    writeln!(
        f,
        "pub fn get_embedded_query(language: &str, filename: &str) -> Option<&'static str> {{"
    )
    .unwrap();
    writeln!(f, "    match (language, filename) {{").unwrap();

    for &lang in EMBEDDED_QUERY_DIRS {
        let lang_dir = queries_root.join(lang);
        if !lang_dir.is_dir() {
            continue;
        }
        let mut entries: Vec<_> = fs::read_dir(&lang_dir)
            .expect("Failed to read query dir")
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "scm"))
            .collect();
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let fname = entry.file_name().to_string_lossy().into_owned();
            let abs_path = entry.path().canonicalize().unwrap();
            writeln!(
                f,
                "        ({lang:?}, {fname:?}) => Some(include_str!({:?})),",
                abs_path.to_string_lossy()
            )
            .unwrap();
        }
    }

    writeln!(f, "        _ => None,").unwrap();
    writeln!(f, "    }}").unwrap();
    writeln!(f, "}}").unwrap();
}
