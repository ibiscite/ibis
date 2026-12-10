//! A pack sent to a service the person signed in to, as a draft only they
//! see until they publish it there. The pack is written as a folder in a
//! private temporary place, uploaded file by file, then removed.

use super::super::*;
use crate::request::ShareRequest;
use std::path::PathBuf;

/// Where a pack went: the draft's page, to open and publish.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UploadResult {
    /// The draft's page on the service.
    pub link: String,
    /// Each file uploaded, by its name there.
    pub files: Vec<String>,
    /// What the pack left out, as `pack` reports it.
    pub pack: ShareResult,
}

impl Engine {
    /// Make the pack `request` describes and upload it to Zenodo as a draft
    /// titled `title`. Needs Online actions on; `token` is used for this
    /// call only and never kept.
    pub fn share_to_zenodo(
        &self,
        request: &ShareRequest,
        title: Option<&str>,
        token: &str,
        sandbox: bool,
        cancel: &Cancellation,
    ) -> Result<UploadResult, EngineError> {
        let http = self.online_http(cancel)?;
        let staged = tempfile::Builder::new()
            .prefix("ibis-upload-")
            .tempdir()
            .map_err(|failure| super::written(&failure))?;
        let folder = staged.path().join("pack");
        let pack = self
            .share(
                &ShareRequest {
                    folder: true,
                    destination: Some(folder.clone()),
                    ..request.clone()
                },
                cancel,
            )?
            .value;
        // Zenodo keeps no folders: an attached file keeps its own name.
        let mut files: Vec<(String, PathBuf)> = Vec::new();
        for file in &pack.files {
            let name = file.path.rsplit('/').next().unwrap_or(&file.path).to_owned();
            if files.iter().any(|(taken, _)| taken.eq_ignore_ascii_case(&name)) {
                continue;
            }
            files.push((name, folder.join(&file.path)));
        }
        let list = std::fs::read_to_string(folder.join(super::READING_LIST)).unwrap_or_default();
        let description = list
            .find("<ol>")
            .zip(list.find("</ol>"))
            .map_or(String::new(), |(start, end)| {
                list[start..end + "</ol>".len()].to_owned()
            });
        let title = title
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                crate::catalogue::text_in(
                    ibis_core::contract::Language::English,
                    "app-share-page-title",
                    None,
                    &[],
                )
                .unwrap_or_default()
            });
        let draft = crate::online::zenodo::draft(&http, token, sandbox, &title, &description, &files, cancel)?;
        Ok(UploadResult {
            link: draft.link,
            files: files.into_iter().map(|(name, _)| name).collect(),
            pack,
        })
    }
}
