//! Reading and writing builds: PoB's build folder, export codes and share links.

use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::alphabet::URL_SAFE;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

use crate::lua::{deflate, inflate};

const CODE: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// PoB's build folder.
pub struct Library {
    root: PathBuf,
}

impl Library {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Names of all saved builds, with `/` between subfolders, most recently changed first.
    pub fn list(&self) -> Result<Vec<String>> {
        let mut found = Vec::new();
        if self.root.is_dir() {
            collect(&self.root, "", &mut found)?;
        }
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        Ok(found.into_iter().map(|(_, name)| name).collect())
    }

    pub fn read(&self, name: &str) -> Result<String> {
        let path = self.path(name)?;
        if !path.is_file() {
            bail!("no saved build named '{name}'. Use list_builds to see the names");
        }
        std::fs::read_to_string(&path).with_context(|| format!("could not read {}", path.display()))
    }

    /// Writes a build without ever leaving a half-written file behind.
    pub fn write(&self, name: &str, xml: &str, overwrite: bool) -> Result<PathBuf> {
        let path = self.path(name)?;
        let folder = path.parent().expect("a build path is inside the root");
        std::fs::create_dir_all(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(xml.as_bytes())?;
        if overwrite {
            if path.is_file() {
                std::fs::copy(&path, path.with_extension("xml.bak"))
                    .context("could not back up the existing build, so it was left alone")?;
            }
            file.persist(&path)?;
        } else {
            file.persist_noclobber(&path).map_err(|e| {
                if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                    anyhow::anyhow!("a build named '{name}' already exists. Choose another name, or set overwrite if the user wants it replaced")
                } else {
                    e.error.into()
                }
            })?;
        }
        Ok(path)
    }

    /// Turns a build name into a path that cannot leave the build folder.
    fn path(&self, name: &str) -> Result<PathBuf> {
        let name = name.trim();
        let relative = Path::new(name);
        let inside = relative.components().all(|c| matches!(c, Component::Normal(_)));
        let valid = !name.contains(|c: char| c.is_control() || r#"<>:"|?*"#.contains(c));
        if name.is_empty() || !inside || !valid || name.ends_with(['.', ' ', '/', '\\']) {
            bail!("'{name}' is not a usable build name");
        }
        Ok(self.root.join(format!("{name}.xml")))
    }
}

fn collect(
    folder: &Path,
    prefix: &str,
    found: &mut Vec<(std::time::SystemTime, String)>,
) -> Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), &format!("{prefix}{name}/"), found)?;
        } else if let Some(stem) = name.strip_suffix(".xml") {
            found.push((entry.metadata()?.modified()?, format!("{prefix}{stem}")));
        }
    }
    Ok(())
}

pub fn encode(xml: &str) -> Result<String> {
    Ok(CODE.encode(deflate(xml.as_bytes())?))
}

pub fn decode(code: &str) -> Result<String> {
    let code: String = code
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            c => c,
        })
        .collect();
    let bytes = CODE.decode(code).context("this is not a Path of Building export code")?;
    let xml = inflate(&bytes).context("this export code is damaged or incomplete")?;
    Ok(String::from_utf8(xml)?)
}

/// Rejects anything that is not a PoE2 build before it replaces the current one.
pub fn check(xml: &str) -> Result<()> {
    if xml.contains("<PathOfBuilding2") {
        Ok(())
    } else if xml.contains("<PathOfBuilding") {
        bail!("this build is for Path of Exile 1")
    } else {
        bail!("this is not a Path of Building build")
    }
}

/// Reads a Path of Exile 2 Build Planner file: a name in the game's BuildPlanner folder, or a full path.
/// Returns the file's name without its extension, and its text.
pub fn read_planner(file: &str) -> Result<(String, String)> {
    let path = planner_path(file, dirs::document_dir())?;
    let text = std::fs::read_to_string(&path).with_context(|| format!("could not read {}", path.display()))?;
    let name = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    Ok((name, text))
}

/// Only ever names a `.build` file, so no other file can be read through this tool.
fn planner_path(file: &str, documents: Option<PathBuf>) -> Result<PathBuf> {
    let file = file.trim();
    let path = if file.to_lowercase().ends_with(".build") {
        PathBuf::from(file)
    } else {
        PathBuf::from(format!("{file}.build"))
    };
    if path.is_absolute() {
        return Ok(path);
    }
    let Some(documents) = documents else {
        bail!("could not find the Documents folder; give the full path of the .build file");
    };
    Ok(documents.join("My Games").join("Path of Exile 2").join("BuildPlanner").join(path))
}

/// Where each supported site serves the raw code, matching PoB's own `BuildSiteTools.lua`.
const SITES: &[(&str, &str, &str)] = &[
    ("maxroll.gg/poe2/pob/", "https://maxroll.gg/poe2/api/pob/", ""),
    ("pob.codes/b/", "https://api.pob.codes/", "/raw"),
    ("pobb.in/", "https://pobb.in/pob/", ""),
    ("poe.ninja/poe2/pob/", "https://poe.ninja/poe2/pob/raw/", ""),
    ("poe2.ninja/pob/", "https://poe.ninja/poe2/pob/raw/", ""),
    ("poe2db.tw/pob/", "https://poe2db.tw/pob/", "/raw"),
    ("pastebin.com/", "https://pastebin.com/raw/", ""),
    ("rentry.co/", "https://rentry.co/paste/", "/raw"),
];

fn raw_url(link: &str) -> Result<String> {
    let link = link.trim().trim_start_matches("https://").trim_end_matches('/');
    SITES
        .iter()
        .find_map(|(page, before, after)| {
            let id = link.strip_prefix(page)?;
            let valid = !id.is_empty()
                && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-/".contains(c));
            valid.then(|| format!("{before}{id}{after}"))
        })
        .context("unsupported link. Use one from pobb.in, maxroll.gg, poe.ninja, pob.codes, poe2db.tw, pastebin.com or rentry.co")
}

/// Downloads the build behind a share link.
pub fn download(link: &str) -> Result<String> {
    let url = raw_url(link)?;
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!("pob2-mcp/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let code = agent
        .get(&url)
        .call()
        .and_then(|mut response| response.body_mut().read_to_string())
        .with_context(|| format!("could not download {url}"))?;
    decode(&code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_codes_round_trip() {
        let xml = "<PathOfBuilding2>บิลด์</PathOfBuilding2>".repeat(50);
        assert_eq!(decode(&encode(&xml).unwrap()).unwrap(), xml);
    }

    #[test]
    fn build_names_stay_inside_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        let library = Library::new(folder.path().join("Builds"));
        for name in ["../evil", "C:/evil", "/evil", "a/../../evil", "", "a:b", "dir/"] {
            assert!(library.write(name, "x", true).is_err(), "{name:?} was accepted");
        }
        library.write("League/Bow ธนู", "x", false).unwrap();
        assert_eq!(library.list().unwrap(), ["League/Bow ธนู"]);
    }

    #[test]
    fn saving_protects_existing_builds() {
        let folder = tempfile::tempdir().unwrap();
        let library = Library::new(folder.path().into());
        library.write("a", "old", false).unwrap();
        assert!(library.write("a", "new", false).is_err());
        assert_eq!(library.read("a").unwrap(), "old");
        let path = library.write("a", "new", true).unwrap();
        assert_eq!(library.read("a").unwrap(), "new");
        assert_eq!(std::fs::read_to_string(path.with_extension("xml.bak")).unwrap(), "old");
    }

    #[test]
    fn planner_names_only_reach_build_files() {
        let documents = PathBuf::from("C:/Users/me/Documents");
        let folder = documents.join("My Games").join("Path of Exile 2").join("BuildPlanner");
        assert_eq!(planner_path("Spectral", Some(documents.clone())).unwrap(), folder.join("Spectral.build"));
        assert_eq!(planner_path("Plan 1.0", Some(documents.clone())).unwrap(), folder.join("Plan 1.0.build"));
        assert_eq!(planner_path("C:/x/plan.BUILD", None).unwrap(), PathBuf::from("C:/x/plan.BUILD"));
        assert_eq!(planner_path("C:/x/secrets.txt", None).unwrap(), PathBuf::from("C:/x/secrets.txt.build"));
        assert!(planner_path("plan", None).is_err(), "a bare name needs the Documents folder");
    }

    #[test]
    fn links_only_reach_known_sites() {
        assert_eq!(raw_url("https://pobb.in/abc-1_").unwrap(), "https://pobb.in/pob/abc-1_");
        assert_eq!(raw_url("https://poe.ninja/poe2/pob/1a2").unwrap(), "https://poe.ninja/poe2/pob/raw/1a2");
        for link in ["https://example.com/x", "https://pobb.in/", "https://pobb.in/a?b", "https://pobb.in.evil.com/a", "http://localhost/"] {
            assert!(raw_url(link).is_err(), "{link} was accepted");
        }
    }
}
