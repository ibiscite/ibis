# Fluent UI for the Word task pane

- [@fluentui/web-components 3.2.5](https://registry.npmjs.org/@fluentui/web-components/-/web-components-3.2.5.tgz), MIT.
  Copy `dist/web-components.min.js` from the npm tarball as published.
  This is Microsoft's smallest browser bundle (267,522 bytes). It registers the
  components and exposes `Fluent.setTheme`. Its bundled dependency notices are
  in [NOTICE-fluent-web-components.txt](NOTICE-fluent-web-components.txt).
  The package omits the licence file, so
  [LICENSE-fluent-web-components.txt](LICENSE-fluent-web-components.txt) is
  from the [source revision](https://github.com/microsoft/fluentui/blob/fdb83fedb4b39a8656c2358c9d6b6ba325e672be/LICENSE).
- [@fluentui/tokens 1.0.0-alpha.25](https://registry.npmjs.org/@fluentui/tokens/-/tokens-1.0.0-alpha.25.tgz), MIT.
  `fluent-themes.mjs` exports the published `webLightTheme` and `webDarkTheme`
  objects serialized from the tarball's CommonJS entry point.
  See [LICENSE-fluent-tokens.txt](LICENSE-fluent-tokens.txt).
- [@fluentui/svg-icons 1.1.347](https://registry.npmjs.org/@fluentui/svg-icons/-/svg-icons-1.1.347.tgz), MIT.
  [taskpane.html](../taskpane.html) inlines the regular 16 px paths for
  search, dismiss, arrow clockwise, chevron down/up/right, warning, error
  circle, info, checkmark circle, text font, document, link and add.
  The package omits its licence file. [LICENSE-fluent-system-icons.txt](LICENSE-fluent-system-icons.txt)
  is from the [source revision](https://github.com/microsoft/fluentui-system-icons/blob/4e8620a7c6ba5fba3f3f3f6908dd06b3a9332be6/LICENSE).

Fetch the npm tarballs with `npm pack` in a scratch directory. Ibis embeds
the shipped Fluent files and serves them over the Word pane's localhost
origin. The repository has no npm install or build step.
