//! What the desktop apps' Demo asks of `ibis`: a folder that lives as long as
//! the Demo, and its drafts rendered by the person's own Pandoc or LaTeX.
//! Both work only on copies inside that folder.
use ibis_engine::agent_apps::executable;
use ibis_engine::demo;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const RENDER_DEADLINE: Duration = Duration::from_secs(30);
const MAX_DRAFT_BYTES: u64 = 1 << 20;
/// The person has not installed the tool this draft needs.
const NO_TOOL: u8 = 4;

/// Runs a Demo mode of the command line, or says it is none.
pub fn run(arguments: &[std::ffi::OsString]) -> Option<u8> {
    let result = match arguments {
        [_, mode, source @ ..] if mode == "__demo_profile" && source.len() < 2 => {
            profile(source.first().map(Path::new)).map(|()| 0)
        }
        [_, mode, folder, tab] if mode == "__demo_render" => render(Path::new(folder), tab.to_str()),
        _ => return None,
    };
    Some(result.unwrap_or(1))
}

/// Makes a Demo's settings folder, prints its path, and removes it once the
/// app closes this process's input, which also happens when the app crashes.
fn profile(source: Option<&Path>) -> io::Result<()> {
    let refused = || io::Error::from(io::ErrorKind::PermissionDenied);
    // In a test build the Demo stays inside the profile the test tools marked.
    let base = if ibis_os::own::may_touch() {
        std::env::temp_dir()
    } else if ibis_os::paths::test_profile() {
        std::env::var_os("IBIS_CONFIG_DIR")
            .map(PathBuf::from)
            .ok_or_else(refused)?
    } else {
        return Err(refused());
    };
    // The manuscript reader opens every folder on the way without following links.
    #[cfg(unix)]
    let base = std::fs::canonicalize(base)?;
    let folder = tempfile::Builder::new().prefix("IbisDemo-").tempdir_in(base)?;
    let own = ibis_os::paths::settings_file().map(|file| ibis_engine::settings::load(&file));
    let own = own.and_then(|own| own.cites().ok().cloned()).unwrap_or_default();
    demo::prepare(folder.path(), source, &own)?;
    let mut output = io::stdout().lock();
    writeln!(output, "{}", folder.path().display())?;
    output.flush()?;
    drop(output);
    io::copy(&mut io::stdin().lock(), &mut io::sink())?;
    // The Demo's own engine may still be writing its last file.
    let path = folder.keep();
    let until = Instant::now() + Duration::from_secs(5);
    while std::fs::remove_dir_all(&path).is_err() && path.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Renders the draft on standard input as `tab`'s kind and prints the file made.
fn render(folder: &Path, tab: Option<&str>) -> io::Result<u8> {
    let mut draft = String::new();
    io::stdin().lock().take(MAX_DRAFT_BYTES).read_to_string(&mut draft)?;
    let library = demo::library_file(folder).ok_or(io::ErrorKind::NotFound)?;
    let output = tempfile::Builder::new().prefix("Preview-").tempdir_in(folder)?;
    let made = match tab {
        Some("markdown") => match tool("pandoc", "IBIS_DEMO_PANDOC") {
            Some(tool) => markdown(&draft, &tool, &library, output.path())?,
            None => return Ok(NO_TOOL),
        },
        Some("latex") => match tool("latexmk", "IBIS_DEMO_LATEXMK") {
            Some(tool) => latex(&draft, &tool, &library, folder, output.path())?,
            None => return Ok(NO_TOOL),
        },
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    // It goes with the Demo's folder.
    let _ = output.keep();
    println!("{}", made.display());
    Ok(0)
}

/// The folders a program may be in: the path, and where installers put it on a
/// Mac, whose apps do not get the terminal's path.
fn program_dirs() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).filter(|dir| dir.is_absolute()).collect();
    if cfg!(target_os = "macos") {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/Library/TeX/texbin"].map(PathBuf::from));
    }
    dirs
}

/// `name` as `setting` or the path has it.
fn tool(name: &str, setting: &str) -> Option<PathBuf> {
    if let Some(chosen) = std::env::var_os(setting).map(PathBuf::from) {
        return Some(chosen).filter(|path| path.is_absolute() && executable(path));
    }
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    program_dirs()
        .into_iter()
        .map(|dir| dir.join(&file))
        .find(|path| executable(path))
}

fn markdown(draft: &str, tool: &Path, library: &Path, output: &Path) -> io::Result<PathBuf> {
    std::fs::write(output.join("notes.md"), draft)?;
    let mut records: Vec<serde_json::Map<String, serde_json::Value>> =
        serde_json::from_slice(&std::fs::read(library)?).map_err(io::Error::other)?;
    // Pandoc resolves an @key against CSL JSON's id.
    for record in &mut records {
        let key = record.get("citation-key").cloned().ok_or(io::ErrorKind::InvalidData)?;
        record.insert("id".into(), key);
    }
    std::fs::write(
        output.join("References.json"),
        serde_json::to_vec(&records).map_err(io::Error::other)?,
    )?;
    finish(
        Command::new(tool)
            .args(["--sandbox", "--from=markdown-raw_html", "--standalone", "--citeproc"])
            .args(["--bibliography", "References.json", "--metadata", "pagetitle=Ibis Demo"])
            .args(["--output", "Notes.html", "notes.md"])
            .current_dir(output),
    )?;
    Ok(output.join("Notes.html"))
}

fn latex(draft: &str, tool: &Path, library: &Path, profile: &Path, output: &Path) -> io::Result<PathBuf> {
    let records: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(library)?).map_err(io::Error::other)?;
    let keys: Vec<_> = records
        .iter()
        .filter_map(|record| record["citation-key"].as_str())
        .collect();
    std::fs::write(output.join("keys.txt"), keys.join("\n"))?;
    finish(
        Command::new(std::env::current_exe()?)
            .args(["bib", "export", "--bibtex", "--keys-from"])
            .arg(output.join("keys.txt"))
            .arg("--file")
            .arg(library)
            .arg("--to")
            .arg(output.join("references.bib"))
            .current_dir(output)
            .env("IBIS_CONFIG_DIR", profile),
    )?;
    let chapter = format!(
        "\\documentclass[11pt]{{article}}\n\\usepackage[round]{{natbib}}\n\\begin{{document}}\n{draft}\n\
         \\bibliographystyle{{plainnat}}\n\\bibliography{{references}}\n\\end{{document}}\n"
    );
    std::fs::write(output.join("Chapter.tex"), chapter)?;
    // The tool's own folder first: latexmk finds its pdfLaTeX there.
    let dirs = tool.parent().map(Path::to_path_buf).into_iter().chain(program_dirs());
    finish(
        Command::new(tool)
            .args(["-norc", "-pdf", "-interaction=nonstopmode", "-halt-on-error"])
            .args(["-pdflatex=pdflatex -no-shell-escape %O %S", "Chapter.tex"])
            .current_dir(output)
            .env("PATH", std::env::join_paths(dirs).map_err(io::Error::other)?)
            .envs(["TEXMFHOME", "TEXMFCONFIG", "TEXMFVAR"].map(|name| (name, output)))
            .envs([("openin_any", "p"), ("openout_any", "p")]),
    )?;
    Ok(output.join("Chapter.pdf"))
}

/// Runs one tool quietly, for at most [`RENDER_DEADLINE`].
fn finish(command: &mut Command) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window over the Demo.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let until = Instant::now() + RENDER_DEADLINE;
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other("the tool failed"))
            };
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
