import { readFile } from "node:fs/promises";
import { stripTypeScriptTypes } from "node:module";

export const sharedModules = ["keys", "icon-art"];

export async function sharedSource(name) {
  return stripTypeScriptTypes(await readFile(new URL(`./shared/${name}.ts`, import.meta.url), "utf8"));
}

export async function sharedArt() {
  return (await import(`data:text/javascript,${encodeURIComponent(await sharedSource("icon-art"))}`)).art;
}

/** Load the same key module at build time, without writing generated files. */
export async function sharedKeys() {
  return import(`data:text/javascript,${encodeURIComponent(await sharedSource("keys"))}`);
}
