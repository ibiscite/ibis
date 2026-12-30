//! A pack of references as an unpublished Zenodo draft, or as a secret GitHub Gist.
mod gist;
mod zenodo;

use super::sending::{Sends, Service};
use super::{Ability, Online, Reads, Run, Takes};
use crate::service::accounts::ServiceAccount;
use ibis_os::secrets::Account;

pub(super) static ABILITY: Ability = Ability {
    mode: None,
    id: "upload",
    docs: "Upload a pack of references to Zenodo, as a draft only you can publish, or to a secret GitHub Gist.",
    help: include_str!("help.md"),
    after_help: Some("Examples:\n  ibis upload vale2024lanterns --to zenodo"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Pack],
    asks: &[],
    offer_if: None,
    online: Online::Asks(&[]),
    lookup: None,
    for_apps: None,
    run: Run::Send(&SENDS),
};

static SENDS: Sends = Sends {
    title: "upload-title",
    setup: "upload-setup",
    unknown: "upload-unknown",
    to: &[
        Service {
            account: ServiceAccount {
                name: "zenodo",
                // Preserve the Mac Keychain identity, including capitalization.
                store: Account {
                    service: "com.ibiscite.ibis.native",
                    name: "Zenodo",
                },
                label: "upload-zenodo",
                help: "upload-zenodo-help",
                manage: "https://zenodo.org/account/settings/applications",
                dashboard: "https://zenodo.org/me/uploads",
                quiet: false,
                environment: None,
            },
            label: "upload-draft",
            audience: "upload-review-draft",
            attachments: true,
            most_files: zenodo::MAX_FILES,
            most_text: usize::MAX,
            send: |sending, files| zenodo::draft(sending, zenodo::API, files),
        },
        Service {
            account: ServiceAccount {
                name: "zenodo-sandbox",
                store: Account {
                    service: "com.ibiscite.ibis.native",
                    name: "Zenodo Sandbox",
                },
                label: "upload-zenodo-sandbox",
                help: "upload-sandbox-help",
                manage: "https://sandbox.zenodo.org/account/settings/applications",
                dashboard: "https://sandbox.zenodo.org/me/uploads",
                quiet: true,
                environment: None,
            },
            label: "upload-draft",
            audience: "upload-review-draft",
            attachments: true,
            most_files: zenodo::MAX_FILES,
            most_text: usize::MAX,
            send: |sending, files| zenodo::draft(sending, zenodo::SANDBOX_API, files),
        },
        Service {
            account: ServiceAccount {
                name: "gist",
                store: Account {
                    service: "com.ibiscite.ibis",
                    name: "gist.github.com",
                },
                label: "upload-gist",
                help: "upload-gist-help",
                manage: "https://github.com/settings/tokens",
                dashboard: gist::GISTS,
                quiet: false,
                environment: None,
            },
            label: "upload-gist-make",
            audience: "upload-review-gist",
            attachments: false,
            most_files: gist::MAX_FILES,
            most_text: gist::MAX_FILE_BYTES,
            send: gist::create,
        },
    ],
};

#[cfg(test)]
mod tests;
