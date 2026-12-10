//! A pack sent to a service the person signed in to: a Zenodo draft only
//! they see until they publish it there, or a secret Gist of its text. The pack is written as a folder in a
//! private temporary place, uploaded file by file, then removed.

use super::super::*;
use crate::request::ShareRequest;
use ibis_core::contract::home::HomeUploadService;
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
    /// Make the pack `request` describes and send it to `to` as a draft or
    /// secret Gist titled `title`. Needs Online actions on; the token is
    /// used for this call only and never kept.
    pub fn share_upload(
        &self,
        request: &ShareRequest,
        title: Option<&str>,
        to: &HomeUploadService,
        cancel: &Cancellation,
    ) -> Result<UploadResult, EngineError> {
        let http = self.online_http(cancel)?;
        let gist = matches!(to, HomeUploadService::Gist { .. });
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
                    // A Gist holds text: no attached files, and no numbers
                    // that would name files it does not hold.
                    pdfs: request.pdfs && !gist,
                    ..request.clone()
                },
                cancel,
            )?
            .value;
        // Neither service keeps folders: an attached file keeps its own name.
        let mut files: Vec<(String, PathBuf)> = Vec::new();
        for file in &pack.files {
            let name = file.path.rsplit('/').next().unwrap_or(&file.path).to_owned();
            if files.iter().any(|(taken, _)| taken.eq_ignore_ascii_case(&name)) {
                continue;
            }
            files.push((name, folder.join(&file.path)));
        }
        let list = std::fs::read_to_string(folder.join(super::READING_LIST)).unwrap_or_default();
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
        let link = match to {
            HomeUploadService::Zenodo { token, sandbox } => {
                let description = list
                    .find("<ol>")
                    .zip(list.find("</ol>"))
                    .map_or(String::new(), |(start, end)| {
                        list[start..end + "</ol>".len()].to_owned()
                    });
                crate::online::zenodo::draft(&http, token, *sandbox, &title, &description, &files, cancel)?.link
            }
            HomeUploadService::Gist { token } => {
                let mut texts = Vec::with_capacity(files.len());
                for (name, path) in &files {
                    let text = std::fs::read_to_string(path).map_err(|_| EngineError::new(ErrorCode::Internal))?;
                    texts.push((name.clone(), text));
                }
                crate::online::gist::create(&http, token, &title, &texts, cancel)?
            }
        };
        Ok(UploadResult {
            link,
            files: files.into_iter().map(|(name, _)| name).collect(),
            pack,
        })
    }
}
