// SPDX-License-Identifier: MIT
class IbisSettings extends PluginSettingTab {
  constructor(plugin) {
    super(plugin.app, plugin);
    this.plugin = plugin;
  }

  /**
   * The rows of the tab in their groups, each drawn by its own `render`.
   * Obsidian 1.13 and later draw them from `getSettingDefinitions`, which also
   * puts them in the settings search; older versions call `display`.
   */
  groups() {
    const preview = word("languagePreview");
    const info = preview ? [{ id: "language", items: [{ name: "Ibis", desc: preview, render: () => {} }] }] : [];
    if (!DESKTOP) return info;
    const settings = this.plugin.settings;
    const save = (key) => (value) => {
      // Not `settings`: a sync may have put new ones in its place since this was drawn.
      this.plugin.settings[key] = value;
      this.plugin.apply();
      return this.plugin.saveSettings();
    };
    // A name being typed is saved at each letter and used once typing pauses, so half a path is never looked for.
    const type = (key) => (value) => {
      this.plugin.settings[key] = value;
      window.clearTimeout(this.plugin.typing);
      this.plugin.typing = window.setTimeout(() => this.plugin.apply(), 800);
      return this.plugin.saveSettings();
    };
    return [
      ...info,
      {
        items: [
          {
            name: word("searching"),
            desc: word("searchingAbout"),
            render: (setting) => {
              // Not by setDesc: Obsidian 1.13 draws a row again when that is called.
              const say = (text) => setting.descEl.setText(text);
              this.plugin.engine.start().then(() => say(librariesInUse(this.plugin)), (error) => say(error.message));
            },
          },
          {
            name: word("libraryFiles"),
            desc: word("libraryFilesAbout"),
            aliases: ["BibTeX", "BibLaTeX", "CSL-JSON", "RIS"],
            render: (setting) => setting.addTextArea((text) => text.setPlaceholder("/path/to/references.bib").setValue(settings.file).onChange(type("file"))),
          },
          {
            name: "Zotero",
            desc: word("zoteroAbout"),
            render: (setting) => setting.addToggle((toggle) => toggle.setValue(settings.zotero).onChange(save("zotero"))),
          },
          {
            name: word("command"),
            desc: word("commandAbout"),
            aliases: ["ibis", "PATH"],
            render: (setting) => setting.addText((text) => text.setPlaceholder("ibis").setValue(settings.command).onChange(type("command"))),
          },
        ],
      },
      {
        heading: word("citations"),
        items: [
          {
            name: word("suggest"),
            desc: word("suggestAbout"),
            aliases: ["@"],
            render: (setting) =>
              setting
                .addDropdown((menu) => {
                  for (const [value, label] of Object.entries(TRIGGERS)) menu.addOption(value, label);
                  menu.setValue(settings.trigger).onChange(save("trigger"));
                })
                .addToggle((toggle) => toggle.setValue(settings.suggest).onChange(save("suggest"))),
          },
          {
            name: word("style"),
            desc: word("styleAbout"),
            aliases: ["CSL"],
            render: (setting) =>
              setting.addDropdown((menu) => {
                const follow = () => menu.addOption("", word("styleFollow", { style: this.plugin.choices?.style_name || "" }));
                follow();
                if (settings.style) menu.addOption(settings.style, settings.style);
                menu.setValue(settings.style).onChange(save("style"));
                // The styles Ibis carries, curated ones first, once the command answers.
                this.plugin.engine
                  .call("styles", {})
                  .then((answer) => {
                    menu.selectEl.empty();
                    const styles = answer.styles.filter((one) => one.curated);
                    follow();
                    if (settings.style && !styles.some((one) => one.id === settings.style)) styles.unshift({ id: settings.style, title: settings.style });
                    for (const one of styles) menu.addOption(one.id, one.title);
                    menu.setValue(settings.style);
                  })
                  .catch(() => {});
              }).addButton((button) =>
                button.setButtonText(word("browseStyles")).onClick(() =>
                  new StyleModal(this.plugin, settings.style, async (one) => {
                    await save("style")(one.id);
                    this.redraw();
                  }).open(),
                ),
              ),
          },
          {
            name: word("render"),
            desc: word("renderAbout"),
            render: (setting) => setting.addToggle((toggle) => toggle.setValue(settings.render).onChange(save("render"))),
          },
        ],
      },
      {
        heading: word("referenceNotes"),
        items: [
          {
            name: word("folder"),
            desc: word("folderAbout"),
            render: (setting) => setting.addText((text) => text.setPlaceholder("References").setValue(settings.notes).onChange(type("notes"))),
          },
          {
            name: word("template"),
            desc: word("templateAbout", { fields: TEMPLATE_FIELDS.map((field) => `{{${field}}}`).join(", ") }),
            render: (setting) => setting.addText((text) => text.setPlaceholder("Templates/Reference.md").setValue(settings.template).onChange(type("template"))),
          },
          {
            name: word("referencesBase"),
            desc: word("referencesBaseAbout"),
            aliases: ["bases"],
            render: (setting) => setting.addButton((button) => button.setButtonText(word("openBase")).onClick(() => openReferencesBase(this.plugin))),
          },
        ],
      },
    ];
  }

  /** Draws the tab again: from its definitions in Obsidian 1.13 and later. */
  redraw() {
    if (this.update) this.update();
    else this.display();
  }

  getSettingDefinitions() {
    // A row's `render` returns its Setting, which Obsidian would take for a cleanup function.
    return this.groups().map(({ id, heading, items }) => ({
      type: "group",
      id: id ?? heading ?? "general",
      heading,
      items: items.map((item) => ({
        ...item,
        render: (setting) => {
          item.render(setting);
        },
      })),
    }));
  }

  display() {
    const { containerEl } = this;
    containerEl.empty();
    for (const { heading, items } of this.groups()) {
      if (heading) new Setting(containerEl).setName(heading).setHeading();
      for (const { name, desc, render } of items) render(new Setting(containerEl).setName(name).setDesc(desc));
    }
  }
}
