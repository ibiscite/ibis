use super::*;

pub(super) struct Module;

impl Destination for Module {
    fn id(&self) -> &'static str {
        ID
    }

    fn row(&self) -> Row {
        integration_row(
            WritingApp::Obsidian,
            RowId::ObsidianVaults,
            "settings-obsidian",
            "settings-obsidian-footer",
            "settings-obsidian-help",
            &["settings-obsidian-words"],
        )
    }

    fn setup(&self, request: IntegrationRequest, _: &Owner) -> Result<IntegrationResult, EngineError> {
        use IntegrationAction::*;
        let language = request.language;
        let text = |id| crate::catalogue::say(language, id, &[]);
        use crate::obsidian;
        let profile = obsidian::profile();
        let profile = profile.as_deref();
        let failed = |folder: &Path| {
            let vault = folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy();
            crate::catalogue::say(language, "settings-obsidian-failed", &[("vault", &vault)])
        };
        let mut problem = None;
        let mut reopen = None;
        if let SetUpVault { path } | RemoveVault { path } = &request.action {
            let setup = matches!(request.action, SetUpVault { .. });
            // A stale switch or an arbitrary path must never grant vault access.
            let folder = Path::new(path);
            if !folder.is_absolute()
                || !obsidian::status(profile)
                    .iter()
                    .any(|v| v.path == folder && v.installed != setup)
            {
                return Err(ErrorCode::BadInput.into());
            }
            match obsidian::change(profile, folder, setup) {
                Ok(_) if setup => reopen = Some(folder),
                Ok(_) => (),
                Err(_) => problem = Some(failed(folder)),
            }
        } else if let UpdateVault { path } = &request.action {
            let folder = Path::new(path);
            if !folder.is_absolute()
                || !obsidian::status(profile)
                    .iter()
                    .any(|v| v.path == folder && v.state() == obsidian::State::Outdated)
            {
                return Err(ErrorCode::BadInput.into());
            }
            if obsidian::bring_up_to_date(folder).is_err() {
                problem = Some(failed(folder));
            } else {
                reopen = Some(folder);
            }
        }
        let vaults = obsidian::status(profile);
        Ok(IntegrationResult {
            status: if vaults.is_empty() {
                text("settings-obsidian-none")
            } else {
                String::new()
            },
            vaults: vaults
                .into_iter()
                .map(|v| {
                    let mut row = vault_row(language, &v);
                    if Some(v.path.as_path()) == reopen {
                        row.status.push('\n');
                        row.status.push_str(&text("settings-obsidian-reopen"));
                    }
                    row
                })
                .collect(),
            problem,
            ..Default::default()
        })
    }
}

fn vault_row(language: Language, vault: &crate::obsidian::Vault) -> IntegrationVault {
    use crate::obsidian::State as VaultState;
    use IntegrationAction::*;
    let path = vault.path.display().to_string();
    let name = vault
        .path
        .file_name()
        .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    let status = match vault.state() {
        VaultState::Absent => "settings-obsidian-vault-off",
        VaultState::Outdated => "settings-obsidian-vault-outdated",
        VaultState::Disabled => "settings-obsidian-vault-disabled",
        VaultState::Enabled => "settings-obsidian-vault-on",
    };
    let toggle = if vault.installed {
        RemoveVault { path: path.clone() }
    } else {
        SetUpVault { path: path.clone() }
    };
    IntegrationVault {
        name,
        path: path.clone(),
        installed: vault.installed,
        status: crate::catalogue::say(language, status, &[]),
        toggle,
        update: (vault.state() == VaultState::Outdated)
            .then(|| button(language, "settings-obsidian-update", UpdateVault { path })),
    }
}
