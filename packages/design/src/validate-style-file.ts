import { readFileSync } from "node:fs";
import { lintComponentStyles } from "./validate-styles.js";

export function lintComponentStyleFile(path: string): string[] {
  const source = readFileSync(path, "utf8");
  return lintComponentStyles(source).map((issue) => `${path}:${issue.line} ${issue.message}`);
}
