//! Link handoff to a local sync provider, and explicit one-shot uploads.
use super::{Work, document::report};
use crate::service::{UploadPlan, accounts};
use ibis_core::contract::ErrorCode;
use ibis_core::contract::home::{CloudService, HomeCloudFolder, HomeResult, HomeUploadOffer};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

impl Work {
    pub(super) fn upload_offers(&self, mut plan: UploadPlan) -> Result<Vec<HomeUploadOffer>, String> {
        if !crate::resting::offered(crate::resting::Resting::Uploads) {
            return Ok(Vec::new());
        }
        let mut offers = plan
            .review(self.engine.online_actions_enabled(), self.words, accounts::read)
            .map_err(|error| self.words.error(error))?;
        if offers.iter().any(|offer| offer.confirmation.is_some()) {
            self.progress.update(|job, _| job.upload = Some(plan));
        } else if let [first, rest @ ..] = offers.as_mut_slice()
            && rest.iter().all(|offer| offer.review == first.review)
        {
            // One recovery for a shared problem such as Online actions being off.
            first.destination = self.words.get("account-uploads");
            first.label.clear();
            offers.truncate(1);
        }
        Ok(offers)
    }

    pub(super) fn upload(&self, plan: Option<UploadPlan>, confirmation: &str) -> Result<HomeResult, String> {
        let changed = || self.words.get("home-upload-changed");
        let upload = plan
            .ok_or_else(changed)?
            .send(&self.engine, confirmation, self.words, &self.cancel, accounts::read)
            .map_err(|error| {
                if error.code == ErrorCode::BadInput && error.reason.is_none() {
                    changed()
                } else {
                    self.words.error(error)
                }
            })?;
        let mut result = report(upload.message, Vec::new(), None);
        if let HomeResult::Report { report } = &mut result {
            report.files = upload.files;
            report.link = Some(upload.link);
        }
        Ok(result)
    }
}

/// The cloud folders on this computer that exist now.
pub(super) fn folders() -> Vec<HomeCloudFolder> {
    let Some(home) = std::env::home_dir() else {
        return Vec::new();
    };
    found(&home, &|name| std::env::var_os(name))
}

/// What `home` and the environment show: macOS File Provider folders and
/// iCloud Drive, OneDrive's own variables on Windows, and Dropbox's
/// `info.json` everywhere it writes one.
fn found(home: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> Vec<HomeCloudFolder> {
    let mut places: Vec<(CloudService, String, PathBuf)> = Vec::new();
    let icloud = [
        home.join("Library/Mobile Documents/com~apple~CloudDocs"),
        home.join("iCloudDrive"),
    ];
    for path in icloud {
        places.push((CloudService::IcloudDrive, String::new(), path));
    }
    // macOS 12.3 and later: one folder per provider and account.
    if let Ok(entries) = std::fs::read_dir(home.join("Library/CloudStorage")) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort();
        for folder in names {
            let (provider, account) = folder.split_once('-').unwrap_or((&folder, ""));
            let service = match provider {
                "Dropbox" => CloudService::Dropbox,
                "GoogleDrive" => CloudService::GoogleDrive,
                "OneDrive" => CloudService::Onedrive,
                "Box" => CloudService::Box,
                _ => CloudService::Other,
            };
            let root = home.join("Library/CloudStorage").join(&folder);
            // Google Drive's own files live in "My Drive"; the rest are shortcuts.
            let path = match service {
                CloudService::GoogleDrive if root.join("My Drive").is_dir() => root.join("My Drive"),
                _ => root,
            };
            let label = if service == CloudService::Other {
                folder.clone()
            } else {
                account.to_owned()
            };
            places.push((service, label, path));
        }
    }
    for variable in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Some(path) = env(variable).filter(|path| !path.is_empty()) {
            places.push((CloudService::Onedrive, String::new(), PathBuf::from(path)));
        }
    }
    let mut dropbox_info = vec![home.join(".dropbox/info.json")];
    for variable in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(base) = env(variable).filter(|base| !base.is_empty()) {
            dropbox_info.push(PathBuf::from(base).join("Dropbox/info.json"));
        }
    }
    let mut saw_dropbox_info = false;
    for info in dropbox_info {
        let Ok(text) = std::fs::read_to_string(&info) else {
            continue;
        };
        let Ok(serde_json::Value::Object(accounts)) = serde_json::from_str(&text) else {
            continue;
        };
        saw_dropbox_info = true;
        for (account, details) in accounts {
            if let Some(path) = details.get("path").and_then(|path| path.as_str()) {
                places.push((CloudService::Dropbox, account, PathBuf::from(path)));
            }
        }
    }
    if !saw_dropbox_info {
        places.push((CloudService::Dropbox, String::new(), home.join("Dropbox")));
    }
    let mut folders: Vec<HomeCloudFolder> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut kept: Vec<(CloudService, String, PathBuf)> = Vec::new();
    for (service, account, path) in places {
        if !path.is_absolute() || !path.is_dir() {
            continue;
        }
        let same = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.contains(&same) {
            continue;
        }
        seen.push(same);
        kept.push((service, account, path));
    }
    for (service, account, path) in &kept {
        let twins = kept.iter().filter(|(other, ..)| other == service).count();
        let name = match service {
            CloudService::Other => account.clone(),
            _ if twins > 1 && !account.is_empty() => format!("{} ({account})", title(*service)),
            _ => title(*service).to_owned(),
        };
        folders.push(HomeCloudFolder {
            service: *service,
            name,
            path: path.to_string_lossy().into_owned(),
        });
    }
    folders
}

fn title(service: CloudService) -> &'static str {
    match service {
        CloudService::IcloudDrive => "iCloud Drive",
        CloudService::Dropbox => "Dropbox",
        CloudService::GoogleDrive => "Google Drive",
        CloudService::Onedrive => "OneDrive",
        CloudService::Box => "Box",
        CloudService::Other => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(found: &[HomeCloudFolder]) -> Vec<(CloudService, &str)> {
        found
            .iter()
            .map(|folder| (folder.service, folder.name.as_str()))
            .collect()
    }

    #[test]
    fn each_services_folder_is_found_where_its_app_keeps_it() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let storage = home.join("Library/CloudStorage");
        for folder in [
            "Library/Mobile Documents/com~apple~CloudDocs",
            "Library/CloudStorage/GoogleDrive-reader@example.org/My Drive",
            "Library/CloudStorage/OneDrive-Personal",
            "Library/CloudStorage/OneDrive-Invented Company",
            "Library/CloudStorage/Box-Box",
            "Library/CloudStorage/InventedSync-Team",
            "Dropbox",
        ] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        let none = |_: &str| None;
        let found = found(home, &none);
        assert_eq!(
            names(&found),
            [
                (CloudService::IcloudDrive, "iCloud Drive"),
                (CloudService::Box, "Box"),
                (CloudService::GoogleDrive, "Google Drive"),
                (CloudService::Other, "InventedSync-Team"),
                (CloudService::Onedrive, "OneDrive (Invented Company)"),
                (CloudService::Onedrive, "OneDrive (Personal)"),
                (CloudService::Dropbox, "Dropbox"),
            ]
        );
        let google = found
            .iter()
            .find(|folder| folder.service == CloudService::GoogleDrive)
            .unwrap();
        assert!(google.path.ends_with("My Drive"), "{}", google.path);
        assert!(found.iter().all(|folder| Path::new(&folder.path).starts_with(home)));
        assert!(storage.is_dir());
    }

    #[test]
    fn windows_and_dropbox_say_where_their_folders_are_and_missing_ones_are_left_out() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let onedrive = home.join("OneDrive - Invented");
        let dropbox = home.join("Invented Dropbox");
        let roaming = home.join("AppData/Roaming");
        std::fs::create_dir_all(&onedrive).unwrap();
        std::fs::create_dir_all(&dropbox).unwrap();
        std::fs::create_dir_all(roaming.join("Dropbox")).unwrap();
        // A plain Dropbox folder is not Dropbox's when info.json says otherwise.
        std::fs::create_dir_all(home.join("Dropbox")).unwrap();
        std::fs::write(
            roaming.join("Dropbox/info.json"),
            serde_json::json!({
                "personal": {"path": dropbox},
                "business": {"path": home.join("gone")},
            })
            .to_string(),
        )
        .unwrap();
        let env = |name: &str| match name {
            "OneDrive" | "OneDriveConsumer" => Some(onedrive.clone().into_os_string()),
            "APPDATA" => Some(roaming.clone().into_os_string()),
            _ => None,
        };
        let found = found(home, &env);
        assert_eq!(
            names(&found),
            [(CloudService::Onedrive, "OneDrive"), (CloudService::Dropbox, "Dropbox")]
        );
        assert_eq!(found[1].path, dropbox.to_string_lossy());
    }
}
