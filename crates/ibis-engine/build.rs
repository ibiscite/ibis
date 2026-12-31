use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../../Cargo.lock");
    println!("cargo::rerun-if-changed=../../Cargo.toml");
    println!("cargo::rerun-if-env-changed=IBIS_BUILD_COMMIT");
    let commit = match env::var("IBIS_BUILD_COMMIT") {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => String::new(),
        Err(error) => return Err(error.into()),
    };
    let short = if commit.is_empty() {
        ""
    } else if commit.len() >= 7 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        &commit[..7]
    } else {
        return Err("IBIS_BUILD_COMMIT must be a hexadecimal commit ID of at least seven characters".into());
    };
    println!("cargo::rustc-env=IBIS_BUILD_COMMIT={short}");
    integrations()?;
    abilities()?;
    write_licences()
}

/// A module's filename is its stable ID.
fn integrations() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=src/integrations");
    let mut ids = HashSet::new();
    let out = PathBuf::from(env::var("OUT_DIR")?);
    for (dir, prefix, interface, item) in [
        ("sources", "sources", "dyn Source", "Module"),
        ("destinations", "destinations", "dyn Destination", "Module"),
        ("sources/catalogues", "lookup", "Catalogue", "SOURCE"),
    ] {
        let kind = dir.strip_prefix("sources/").unwrap_or(dir);
        let dir = Path::new("src/integrations").join(dir);
        if !dir.try_exists()? {
            continue;
        }
        let mut modules = BTreeMap::new();
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let id = path
                .file_stem()
                .and_then(|name| name.to_str())
                .ok_or("invalid module name")?;
            if !id.starts_with(|c: char| c.is_ascii_lowercase())
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !ids.insert(id.to_string())
            {
                return Err(format!("invalid or duplicate integration ID {id:?}").into());
            }
            modules.insert(id.to_owned(), path);
        }
        let mut code = String::new();
        let mut entries = String::new();
        for (id, path) in modules {
            let name = format!("{}_{}", prefix, id.replace('-', "_"));
            let path = path.to_str().ok_or("invalid module path")?;
            code.push_str(&format!(
                "mod {name} {{ const ID: &str = {id:?}; include!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/\", {path:?})); }}\n"
            ));
            entries.push_str(&format!("&{name}::{item},\n"));
        }
        code.push_str(&format!(
            "static {}: &[&{interface}] = &[{entries}];\n",
            kind.to_uppercase()
        ));
        fs::write(out.join(format!("{kind}.rs")), code)?;
    }
    Ok(())
}

/// Every folder in `src/abilities` is one ability, with its words beside the catalogue's.
fn abilities() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=src/abilities");
    println!("cargo::rerun-if-changed=../../locales");
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let mut folders = Vec::new();
    for entry in fs::read_dir("src/abilities")? {
        let path = entry?.path();
        if path.is_dir() {
            folders.push(path);
        }
    }
    folders.sort();
    // Resolve modules at the call in src/abilities/mod.rs. An absolute path
    // here would bind a shared Cargo target directory to the first checkout.
    let mut code = String::from("macro_rules! register_abilities { () => {\n");
    let mut entries = String::new();
    for folder in &folders {
        let name = folder
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("invalid ability name")?;
        code.push_str(&format!("mod {name};\n"));
        entries.push_str(&format!("&{name}::ABILITY, "));
    }
    code.push_str(&format!("pub static ALL: &[&Ability] = &[{entries}];\n"));
    code.push_str("}; }\n");
    fs::write(out.join("abilities.rs"), code)?;
    fs::create_dir_all(out.join("words"))?;
    for entry in fs::read_dir("../../locales")? {
        let path = entry?.path();
        if path.extension().is_none_or(|ext| ext != "ftl") {
            continue;
        }
        let name = path.file_name().ok_or("invalid catalogue name")?;
        let mut words = fs::read_to_string(&path)?;
        for folder in &folders {
            let own = folder.join("words").join(name);
            if own.try_exists()? {
                words.push('\n');
                words.push_str(&fs::read_to_string(own)?);
            }
        }
        fs::write(out.join("words").join(name), words)?;
    }
    Ok(())
}

/// Use the release binaries' dependency graph, including build-time inputs.
/// Offline first, as sandboxed builds need. A fresh checkout that built one
/// package has not downloaded every platform's sources, so it may fetch once.
fn write_licences() -> Result<(), Box<dyn std::error::Error>> {
    let cargo = env::var_os("CARGO").ok_or("Cargo did not name its executable")?;
    let target = env::var("TARGET")?;
    let metadata = |offline: bool| {
        let mut command = Command::new(&cargo);
        command.args(["metadata", "--manifest-path", "../../Cargo.toml", "--locked"]);
        if offline {
            command.arg("--offline");
        }
        command
            .args(["--format-version", "1", "--filter-platform", &target])
            .output()
    };
    let mut output = metadata(true)?;
    if !output.status.success() {
        output = metadata(false)?;
    }
    if !output.status.success() {
        return Err(format!(
            "could not read the licence dependency graph: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let metadata: Value = serde_json::from_slice(&output.stdout)?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("Cargo metadata has no packages")?;
    let members = metadata["workspace_members"]
        .as_array()
        .ok_or("Cargo metadata has no workspace members")?;
    let root = Path::new(
        metadata["workspace_root"]
            .as_str()
            .ok_or("Cargo metadata has no workspace root")?,
    );
    for package in packages.iter().filter(|package| members.contains(&package["id"])) {
        let manifest = Path::new(package["manifest_path"].as_str().ok_or("crate without a manifest")?);
        let path = match manifest.strip_prefix(root) {
            Ok(path) => Path::new("../..").join(path),
            Err(_) => manifest.to_owned(),
        };
        println!("cargo::rerun-if-changed={}", path.display());
    }
    let nodes = metadata["resolve"]["nodes"]
        .as_array()
        .ok_or("Cargo metadata has no dependency graph")?;
    let nodes: HashMap<_, _> = nodes
        .iter()
        .filter_map(|node| Some((node["id"].as_str()?, node)))
        .collect();
    let mut pending: Vec<_> = packages
        .iter()
        .filter_map(|package| {
            matches!(package["name"].as_str(), Some("ibis" | "ibis-native-ffi")).then_some(package["id"].as_str()?)
        })
        .collect();
    let mut included = HashSet::new();
    while let Some(id) = pending.pop() {
        if !included.insert(id) {
            continue;
        }
        if let Some(deps) = nodes.get(id).and_then(|node| node["deps"].as_array()) {
            pending.extend(deps.iter().filter_map(|dep| {
                dep["dep_kinds"]
                    .as_array()?
                    .iter()
                    .any(|kind| kind["kind"].as_str() != Some("dev"))
                    .then_some(dep["pkg"].as_str()?)
            }));
        }
    }
    let mut texts = Vec::new();
    let mut ids = BTreeMap::new();
    let mut components = BTreeMap::new();
    for package in packages {
        if package["source"].is_null() || !package["id"].as_str().is_some_and(|id| included.contains(id)) {
            continue;
        }
        let name = package["name"].as_str().ok_or("crate without a name")?;
        let version = package["version"].as_str().ok_or("crate without a version")?;
        let manifest = Path::new(package["manifest_path"].as_str().ok_or("crate without a manifest")?);
        let directory = manifest.parent().ok_or("crate manifest without a directory")?;
        let mut paths = fs::read_dir(directory)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path.file_name().is_some_and(|name| {
                        let name = name.to_string_lossy().to_ascii_lowercase();
                        ["license", "licence", "copying", "unlicense", "notice"]
                            .iter()
                            .any(|prefix| name.starts_with(prefix))
                    })
            })
            .collect::<Vec<_>>();
        if let Some(file) = package["license_file"].as_str() {
            paths.push(directory.join(file));
        }
        paths.sort();
        paths.dedup();
        let licence_texts = paths
            .into_iter()
            .filter_map(|path| {
                let text = fs::read_to_string(path).ok()?;
                let text = text.trim();
                if text.is_empty() {
                    return None;
                }
                Some(*ids.entry(text.to_owned()).or_insert_with(|| {
                    texts.push(text.to_owned());
                    texts.len() - 1
                }))
            })
            .collect::<Vec<_>>();
        let id = format!("{name}@{version}");
        components.insert(
            id.clone(),
            json!({
                "id": id, "name": name, "version": version,
                "expression": package["license"].as_str().unwrap_or_default(), "texts": licence_texts
            }),
        );
    }
    let out = PathBuf::from(env::var("OUT_DIR")?).join("open-source-licences.json");
    let inventory = json!({ "components": components.into_values().collect::<Vec<_>>(), "texts": texts });
    let contents = serde_json::to_vec(&inventory)?;
    match fs::read(&out) {
        Ok(current) if current == contents => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    fs::write(out, contents)?;
    Ok(())
}
