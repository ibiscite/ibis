// SPDX-License-Identifier: MIT
// Imported by tests that start Ibis: a test must never reach a person's own references or settings.
import { existsSync } from "node:fs";
import { join } from "node:path";

const { IBIS, IBIS_CONFIG_DIR: folder } = process.env;
if (IBIS && !(process.env.IBIS_TEST_PROFILE === "1" && folder && existsSync(join(folder, ".ibis-test-profile")))) {
  throw new Error("These tests need a test profile. Set IBIS_TEST_PROFILE=1, and IBIS_CONFIG_DIR to a new folder that holds only an empty file named .ibis-test-profile.");
}
